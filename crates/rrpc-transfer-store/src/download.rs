use std::marker::PhantomData;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::digest::{Context, SHA256};
use tokio::time::{Instant, timeout_at};

use crate::{Blob, Digest, Failure, Identity, MAX_CHUNK, Part, RangeRead, Transfer, TransfersClient, Verification};

/// The adapter pins the same local version across all reads. Each read returns
/// exactly the requested range, and the length counts only durable contiguous bytes.
pub trait Local: Send {
    fn length(&self) -> u64;
    fn read(&mut self, start: u64, length: u32) -> impl Future<Output = Result<Vec<u8>, Failure>> + Send;
}

/// The adapter persists the identity and absolute deadline with the bytes. Compare
/// the offset, persist bytes and advance the checkpoint before returning. On recovery
/// truncate uncommitted data. Publish atomically installs the object with its metadata.
pub trait Checkpoint: Local {
    fn identity(&self) -> &Identity;
    fn deadline_ms(&self) -> u64;
    fn append(&mut self, start: u64, bytes: &[u8]) -> impl Future<Output = Result<(), Failure>> + Send;
    fn publish(&mut self, checksum: Digest) -> impl Future<Output = Result<Vec<u8>, Failure>> + Send;
}

/// Look up committed metadata and pin its immutable local version before returning.
/// The reader must keep returning that version even if the catalog or path changes.
pub trait Store {
    type Reader: Local;
    fn open(&self, key: &[u8]) -> impl Future<Output = Result<(String, u64, Digest, Self::Reader), Failure>> + Send;
}

#[must_use]
pub struct Stored<T> {
    key: Vec<u8>,
    size: u64,
    checksum: Digest,
    kind: PhantomData<T>,
}

/// An upload can read only the immutable version verified when reopening the object.
#[must_use]
pub struct Pinned<T, R> {
    pub(crate) stored: Stored<T>,
    pub(crate) reader: R,
}

impl<T, R> Pinned<T, R> {
    pub fn stored(&self) -> &Stored<T> {
        &self.stored
    }
}

impl<T: Blob> Stored<T> {
    pub fn key(&self) -> &[u8] {
        &self.key
    }

    pub fn checksum(&self) -> Digest {
        self.checksum
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Reopen using only the trusted local catalog and verified bytes. No remote lease is needed.
    pub async fn reopen<S: Store>(
        store: &S,
        key: &[u8],
        deadline: std::time::Instant,
    ) -> Result<Pinned<T, S::Reader>, Failure> {
        timeout_at(deadline.into(), async {
            let (kind, size, checksum, mut reader) = store.open(key).await?;
            if kind != T::KIND {
                return Err(Failure::IntegrityMismatch);
            }
            verify(&mut reader, size, checksum).await?;
            let stored = Self { key: key.to_vec(), size, checksum, kind: PhantomData };
            Ok(Pinned { stored, reader })
        })
        .await
        .map_err(|_| Failure::Expired)?
    }
}

async fn verify(reader: &mut impl Local, size: u64, expected: Digest) -> Result<(), Failure> {
    if reader.length() != size {
        return Err(Failure::IntegrityMismatch);
    }
    let mut hash = Context::new(&SHA256);
    let mut start = 0;
    while start < size {
        let length = u32::try_from((size - start).min(u64::from(MAX_CHUNK))).map_err(|_| Failure::TooLarge)?;
        let data = reader.read(start, length).await?;
        if data.len() != length as usize {
            return Err(Failure::IntegrityMismatch);
        }
        hash.update(&data);
        start += u64::from(length);
    }
    if hash.finish().as_ref() != expected {
        return Err(Failure::IntegrityMismatch);
    }
    Ok(())
}

#[must_use]
pub enum Download<T> {
    Progress(u64),
    Complete(Stored<T>),
    Incomplete(Failure),
}

pub trait DownloadExt<T: Blob> {
    fn download(
        &self,
        client: &rrpc::Client,
        store: &mut impl Checkpoint,
        chunk: u32,
    ) -> impl Future<Output = rrpc::Result<Download<T>>> + Send;
}

impl<T: Blob> DownloadExt<T> for Transfer<T> {
    /// One bounded checkpoint at a time. Stop between calls to pause a download.
    /// A lost reply leaves the checkpoint authoritative on restart.
    async fn download(
        &self,
        client: &rrpc::Client,
        store: &mut impl Checkpoint,
        chunk: u32,
    ) -> rrpc::Result<Download<T>> {
        if self.identity() != store.identity() {
            return Ok(Download::Incomplete(Failure::SourceUnavailable));
        }
        if !(1..=MAX_CHUNK).contains(&chunk) {
            return Ok(Download::Incomplete(Failure::InvalidRange));
        }
        let expiry =
            UNIX_EPOCH.checked_add(Duration::from_millis(store.deadline_ms())).ok_or(rrpc::Error::Malformed)?;
        let Ok(remaining) = expiry.duration_since(SystemTime::now()) else {
            return Ok(Download::Incomplete(Failure::Expired));
        };
        let until = Instant::now().checked_add(remaining).ok_or(rrpc::Error::Malformed)?;
        let api = TransfersClient::new(client.clone().until(until.into_std()));
        match timeout_at(until, step(self, &api, store, chunk)).await {
            Ok(result) => result,
            Err(_) => Ok(Download::Incomplete(Failure::Expired)),
        }
    }
}
async fn step<T: Blob>(
    reference: &Transfer<T>,
    api: &TransfersClient,
    store: &mut impl Checkpoint,
    chunk: u32,
) -> rrpc::Result<Download<T>> {
    let start = store.length();
    let size = reference.identity().size;
    if start < size {
        let part = match reference.read_range(api, start, chunk).await? {
            Part::Failed(f) => return Ok(Download::Incomplete(f)),
            Part::End => return Ok(Download::Incomplete(Failure::IntegrityMismatch)),
            Part::Data(_, part) => part,
        };
        if let Err(e) = store.append(start, &part.bytes).await {
            return Ok(Download::Incomplete(e));
        }
        if store.length() != start + part.bytes.len() as u64 {
            return Ok(Download::Incomplete(Failure::StorageUnavailable));
        }
        if store.length() < size {
            return Ok(Download::Progress(store.length()));
        }
    }
    let checksum = match reference.identity().verification {
        Verification::Known(d) => d,
        Verification::OnDownload => match api.checksum(reference.identity().clone()).await?.value {
            Ok(d) => d,
            Err(e) => return Ok(Download::Incomplete(e)),
        },
    };
    if let Err(e) = verify(store, size, checksum).await {
        return Ok(Download::Incomplete(e));
    }
    Ok(match store.publish(checksum).await {
        Ok(key) => Download::Complete(Stored { key, size, checksum, kind: PhantomData }),
        Err(e) => Download::Incomplete(e),
    })
}

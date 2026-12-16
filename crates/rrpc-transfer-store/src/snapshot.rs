use std::marker::PhantomData;
use std::sync::Arc;

use ring::digest::{SHA256, digest as hash};

use crate::{Blob, Chunk, Digest, Failure, Identity, MAX_CHUNK, Part, Range, Transfer, TransfersClient, Verification};

pub fn digest(bytes: &[u8]) -> Digest {
    let mut result = [0; 32];
    result.copy_from_slice(hash(&SHA256, bytes).as_ref());
    result
}

pub struct Snapshot<T> {
    reference: Transfer<T>,
    bytes: Arc<[u8]>,
    kind: PhantomData<T>,
}

impl<T: Blob> Snapshot<T> {
    /// The owner must bind this identity to one authorized operation and scope,
    /// and never reuse it for another version even after expiration.
    pub fn new(issuer: [u8; 16], id: [u8; 16], bytes: Arc<[u8]>, verification: Verification) -> rrpc::Result<Self> {
        if let Verification::Known(expected) = verification
            && expected != digest(&bytes)
        {
            return Err(rrpc::Error::Conflict);
        }
        let identity = Identity { issuer, id, kind: T::KIND.into(), size: bytes.len() as u64, verification };
        Ok(Self { reference: Transfer::bind(identity)?, bytes, kind: PhantomData })
    }

    pub fn reference(&self) -> Transfer<T> {
        self.reference.clone()
    }

    pub fn checksum(&self, object: &Identity) -> Result<Digest, Failure> {
        if object != self.reference.identity() {
            return Err(Failure::SourceUnavailable);
        }
        Ok(digest(&self.bytes))
    }

    pub fn read(&self, range: Range) -> Part {
        if range.object != *self.reference.identity() {
            return Part::Failed(Failure::SourceUnavailable);
        }
        if !(1..=MAX_CHUNK).contains(&range.length) {
            return Part::Failed(Failure::InvalidRange);
        }
        if range.start >= range.object.size {
            return Part::End;
        }
        let Ok(start) = usize::try_from(range.start) else {
            return Part::Failed(Failure::InvalidRange);
        };
        let end = start.saturating_add(range.length as usize).min(self.bytes.len());
        let bytes = self.bytes[start..end].to_vec();
        let checksum = digest(&bytes);
        Part::Data(range.object, Chunk { start: range.start, bytes, checksum })
    }
}

pub trait RangeRead {
    fn read_range(
        &self,
        api: &TransfersClient,
        start: u64,
        length: u32,
    ) -> impl Future<Output = rrpc::Result<Part>> + Send;
}

impl<T: Blob> RangeRead for Transfer<T> {
    /// A random read verifies this chunk and never moves a checkpoint.
    async fn read_range(&self, api: &TransfersClient, start: u64, length: u32) -> rrpc::Result<Part> {
        if !(1..=MAX_CHUNK).contains(&length) {
            return Ok(Part::Failed(Failure::InvalidRange));
        }
        let object = self.identity();
        let result = api.read_range(Range { object: object.clone(), start, length }).await?.value;
        let expected = object.size.saturating_sub(start).min(u64::from(length));
        match &result {
            Part::Data(id, chunk)
                if expected > 0
                    && id == object
                    && chunk.start == start
                    && chunk.bytes.len() as u64 == expected
                    && digest(&chunk.bytes) == chunk.checksum =>
            {
                Ok(result)
            }
            Part::End if expected == 0 => Ok(result),
            Part::Failed(_) => Ok(result),
            Part::Data(..) | Part::End => Ok(Part::Failed(Failure::IntegrityMismatch)),
        }
    }
}

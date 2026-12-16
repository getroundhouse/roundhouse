use std::time::Instant;

use super::{Local, Pinned, digest};
use crate::{Blob, Chunk, Failure, Identity, MAX_CHUNK, Receipt, Transfer, TransfersClient, Upload, Verification};

/// Persist the receiver with its target and validate authority on every call.
/// Return the receipt only after committing the updated receiver.
#[rrpc::message]
pub struct Receiver {
    #[n(1)]
    target: Identity,
    #[n(2)]
    #[cbor(with = "rrpc::minicbor::bytes")]
    bytes: Vec<u8>,
}

impl Receiver {
    pub fn new(target: Identity, limit: u64) -> Result<Self, Failure> {
        if target.size > limit {
            return Err(Failure::TooLarge);
        }
        if target.verification == Verification::OnDownload {
            return Err(Failure::IntegrityMismatch);
        }
        Ok(Self { target, bytes: Vec::new() })
    }

    pub fn verified(&self) -> Option<&[u8]> {
        let complete = self.bytes.len() as u64 == self.target.size
            && self.target.verification == Verification::Known(digest(&self.bytes));
        complete.then_some(&self.bytes)
    }

    pub fn stage(&mut self, upload: Upload) -> Receipt {
        let Upload { target, chunk } = upload;
        if target != self.target {
            return Receipt::Failed(Failure::SourceUnavailable);
        }
        let Ok(start) = usize::try_from(chunk.start) else {
            return Receipt::Failed(Failure::InvalidRange);
        };
        let end = start.saturating_add(chunk.bytes.len());
        if end as u64 > target.size
            || start > self.bytes.len()
            || chunk.bytes.len() > MAX_CHUNK as usize
            || (chunk.bytes.is_empty() && target.size > 0)
        {
            return Receipt::Failed(Failure::InvalidRange);
        }
        if digest(&chunk.bytes) != chunk.checksum {
            return Receipt::Failed(Failure::IntegrityMismatch);
        }
        let previous = self.bytes.len();
        if start == previous {
            self.bytes.extend(chunk.bytes);
        } else if self.bytes.get(start..end) != Some(&chunk.bytes) {
            return Receipt::Failed(Failure::IntegrityMismatch);
        }
        if (self.bytes.len() as u64) < target.size {
            return Receipt::Through(self.bytes.len() as u64);
        }
        if self.verified().is_none() {
            self.bytes.truncate(previous);
            return Receipt::Failed(Failure::IntegrityMismatch);
        }
        Receipt::Complete(target)
    }
}

/// Reuse the same destination and pinned source after an uncertain acknowledgement.
/// A duplicate first chunk recovers the receiver's durable prefix.
pub async fn upload<T: Blob>(
    client: &rrpc::Client,
    source: &mut Pinned<T, impl Local>,
    target: Identity,
    deadline: Instant,
) -> rrpc::Result<Result<Transfer<T>, Failure>> {
    let Pinned { stored, reader } = source;
    if target.kind != T::KIND
        || target.size != reader.length()
        || target.size != stored.size()
        || target.verification != Verification::Known(stored.checksum())
    {
        return Ok(Err(Failure::IntegrityMismatch));
    }
    let api = TransfersClient::new(client.clone().until(deadline));
    let mut offset = 0;
    loop {
        let len = u32::try_from((target.size - offset).min(u64::from(MAX_CHUNK))).map_err(|_| rrpc::Error::TooLarge)?;
        let end = offset + u64::from(len);
        let data = match tokio::time::timeout_at(deadline.into(), reader.read(offset, len)).await {
            Ok(Ok(data)) if data.len() == len as usize => data,
            Ok(Ok(_)) => return Ok(Err(Failure::IntegrityMismatch)),
            Ok(Err(e)) => return Ok(Err(e)),
            Err(_) => return Ok(Err(Failure::Expired)),
        };
        let chunk = Chunk { start: offset, checksum: digest(&data), bytes: data };
        let reply = api.stage(Upload { target: target.clone(), chunk }).await?;
        match reply.value {
            Receipt::Failed(e) => return Ok(Err(e)),
            Receipt::Complete(id) if id == target => return Transfer::bind(id).map(Ok),
            Receipt::Through(n) if n >= end && n < target.size => {
                offset = n;
            }
            Receipt::Complete(_) | Receipt::Through(_) => return Ok(Err(Failure::IntegrityMismatch)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejected_final_chunk_preserves_the_last_good_prefix() {
        let id = Identity {
            issuer: [1; 16],
            id: [2; 16],
            kind: "paper".to_owned(),
            size: 6,
            verification: Verification::Known(digest(b"abcdef")),
        };
        let mut receiver = Receiver::new(id.clone(), 6).unwrap();
        let chunk = |start, bytes: &[u8]| Upload {
            target: id.clone(),
            chunk: Chunk { start, bytes: bytes.to_vec(), checksum: digest(bytes) },
        };
        assert!(matches!(receiver.stage(chunk(0, b"abc")), Receipt::Through(3)));
        let prefix = rrpc::encode(&receiver).unwrap();
        assert!(matches!(receiver.stage(chunk(3, b"DEf")), Receipt::Failed(Failure::IntegrityMismatch)));
        assert_eq!(rrpc::encode(&receiver).unwrap(), prefix);
        assert!(matches!(receiver.stage(chunk(3,b"def")), Receipt::Complete(target) if target == id));
        assert_eq!(receiver.verified().unwrap(), b"abcdef");
    }
}

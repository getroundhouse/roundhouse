use std::time::{Duration, SystemTime, UNIX_EPOCH};

use minicbor::{Decode, Encode};

use crate::{Error, Message, Result, decode, encode};

/// Retain from the later of issue and commit to cover clock skew.
pub const RETENTION: Duration = Duration::from_hours(7 * 24);

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
#[cbor(map)]
pub struct Reply<T> {
    #[n(1)]
    pub value: T,
    #[n(2)]
    pub revision: Option<u64>,
}

impl<T> Reply<T> {
    pub fn new(value: T) -> Self {
        Self { value, revision: None }
    }

    pub fn committed(value: T, revision: u64) -> Self {
        Self { value, revision: Some(revision) }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Encode, Decode, minicbor::CborLen)]
#[cbor(map)]
pub struct OperationId {
    #[n(1)]
    #[cbor(with = "minicbor::bytes")]
    key: Vec<u8>,
    #[n(2)]
    issued_ms: u64,
}

impl OperationId {
    pub fn new(key: Vec<u8>, issued_ms: u64) -> Result<Self> {
        let id = Self { key, issued_ms };
        id.validate()?;
        Ok(id)
    }

    pub fn key(&self) -> &[u8] {
        &self.key
    }

    pub fn issued_ms(&self) -> u64 {
        self.issued_ms
    }

    pub fn validate(&self) -> Result<()> {
        if !(1..=256).contains(&self.key.len()) {
            return Err(Error::Malformed);
        }
        let issued = UNIX_EPOCH.checked_add(Duration::from_millis(self.issued_ms)).ok_or(Error::Malformed)?;
        let now = SystemTime::now();
        if now >= issued.checked_add(RETENTION).ok_or(Error::Malformed)? {
            return Err(Error::Expired);
        }
        // Allow small clock differences without extending the retry window indefinitely.
        if issued > now + Duration::from_mins(1) {
            return Err(Error::Malformed);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Operation {
    pub(crate) id: OperationId,
    pub(crate) method: &'static str,
    pub(crate) input: Vec<u8>,
}

/// The application scopes the transaction to the authorized caller and target.
/// The unique key within that scope is `(method, id.key())`. The timestamp limits retries.
/// Persist the identity, fingerprint and original reply together through RETENTION.
/// Keep the same fingerprint algorithm and key across restarts and releases. Protect
/// sensitive reply bytes in storage or use the operation fields with a domain receipt.
pub trait Transaction {
    /// Fingerprint the exact encoded argument tuple. Use a keyed digest for secret inputs.
    fn fingerprint(&self, input: &[u8]) -> [u8; 32];
    fn lookup(&mut self, op: &Operation) -> Result<Option<Receipt>>;
    fn insert(&mut self, op: &Operation, receipt: Receipt) -> Result<()>;
}

#[derive(Encode, Decode)]
#[cbor(map)]
pub struct Receipt {
    #[n(1)]
    #[cbor(with = "minicbor::bytes")]
    fingerprint: [u8; 32],
    #[n(2)]
    #[cbor(with = "minicbor::bytes")]
    reply: Vec<u8>,
}

impl Operation {
    pub fn id(&self) -> &OperationId {
        &self.id
    }

    pub fn method(&self) -> &'static str {
        self.method
    }

    pub fn input(&self) -> &[u8] {
        &self.input
    }

    /// Call after reauthorization inside one serializable transaction. Commit only on
    /// success and roll back on every error. External work needs separate reconciliation.
    pub fn resolve<T: Message, S: Transaction>(
        &self,
        tx: &mut S,
        apply: impl FnOnce(&mut S) -> Result<Reply<T>>,
    ) -> Result<Reply<T>> {
        self.id.validate()?;
        let fingerprint = tx.fingerprint(&self.input);
        if let Some(saved) = tx.lookup(self)? {
            if fingerprint != saved.fingerprint {
                return Err(Error::Conflict);
            }
            return decode(&saved.reply);
        }
        let reply = apply(tx)?;
        tx.insert(self, Receipt { fingerprint, reply: encode(&reply)? })?;
        Ok(reply)
    }
}

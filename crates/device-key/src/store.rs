//! What the app asks of the system's credential store, which each platform's `system` module answers.

use crate::system::STORE;

/// The device's key where this build keeps it. A read is `None` only where the store has said it holds no such key,
/// and never for a failure.
pub trait Store {
    fn read(&self) -> Result<Option<Vec<u8>>, StoreError>;
    fn write(&self, key: &[u8]) -> Result<(), StoreError>;

    /// The key where an earlier build kept it, which moves to where this one keeps it the first time it runs. There's
    /// none unless the app says where.
    fn read_earlier(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    /// Deletes where an earlier build kept the key, once the key has moved.
    fn delete_earlier(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The store didn't answer, or failed, such as where no Secret Service runs on Linux.
    #[error("{STORE} isn't working: {why}")]
    Failed { why: String },
    /// The store is locked, or refused the app, such as where the person cancelled its prompt.
    #[error("{STORE} is locked or refused the app: {why}")]
    Refused { why: String },
    /// More than one entry where the app keeps one, so which holds its key can't be told.
    #[error("{STORE} holds more than one entry where the app keeps its key")]
    Ambiguous,
}

impl StoreError {
    /// `None` where the store said it holds no such entry, which only a read can take as an answer.
    pub fn or_absent<T>(error: keyring_core::Error) -> Result<Option<T>, StoreError> {
        match error {
            keyring_core::Error::NoEntry => Ok(None),
            error => Err(error.into()),
        }
    }
}

impl From<keyring_core::Error> for StoreError {
    fn from(error: keyring_core::Error) -> Self {
        match error {
            keyring_core::Error::NoStorageAccess(why) => Self::Refused { why: why.to_string() },
            keyring_core::Error::PlatformFailure(why) => Self::Failed { why: why.to_string() },
            keyring_core::Error::Ambiguous(_) => Self::Ambiguous,
            other => Self::Failed { why: other.to_string() },
        }
    }
}

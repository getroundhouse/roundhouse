use protocol::client::{ApiError, ErrorCode};
use protocol::worker::held_files::{Held, HeldFilesClient};
use rrpc::{Admission, Error, Message};

use crate::serve::Serves;

impl Serves {
    /// Reads what the hub holds for the command being handled.
    pub(super) async fn fetch<T: Message>(&self, held: &Held<T>) -> Result<T, ApiError> {
        let read = async {
            let hub = self.worker.hub().ok_or(Error::Disconnected)?;
            match HeldFilesClient::new(hub).read(held.id()).snapshot().await? {
                Admission::Accepted(bytes) => rrpc::decode(&bytes.0),
                Admission::Refused(_) => Err(Error::Unavailable),
            }
        };
        read.await.map_err(|error: Error| ApiError::new(ErrorCode::Worker, error.to_string()))
    }
}

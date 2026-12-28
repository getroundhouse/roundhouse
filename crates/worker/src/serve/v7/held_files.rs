use protocol::client::{ApiError, ErrorCode};
use protocol::worker::held_files::{Held, HeldFilesClient, NotHeld};
use rrpc::{Admission, Message};

use super::service::Service;

impl Service {
    /// Reads what the hub holds for the command being handled. Call it before changing anything, since the hub lets go
    /// of the value when its caller leaves.
    pub(super) async fn fetch<T: Message>(&self, held: &Held<T>) -> Result<T, ApiError> {
        let failed =
            |why: String| ApiError::new(ErrorCode::Worker, format!("couldn't read the request's files: {why}"));
        match HeldFilesClient::new(self.hub.clone()).read(held.id()).snapshot().await {
            Ok(Admission::Accepted(bytes)) => rrpc::decode(&bytes.0).map_err(|e| failed(e.to_string())),
            Ok(Admission::Refused(NotHeld::Withdrawn)) => Err(failed("the hub withdrew them".into())),
            Err(error) => Err(failed(error.to_string())),
        }
    }

    pub(super) async fn fetch_any<T: Message>(&self, held: Option<&Held<T>>) -> Result<Option<T>, ApiError> {
        match held {
            Some(held) => self.fetch(held).await.map(Some),
            None => Ok(None),
        }
    }
}

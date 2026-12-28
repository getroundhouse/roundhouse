use protocol::client::{ApiError, ErrorCode};
use protocol::model::SessionId;
use rrpc::Error;

use super::lists::failure;
use super::rpc::Service;
use crate::scheduling::SessionHandle;

impl Service {
    /// Keeps the chat's task going while a client follows it. Expired for a chat the hub doesn't have, or no longer.
    pub(super) async fn chat(&self, id: &SessionId) -> rrpc::Result<SessionHandle> {
        self.hub.scheduled_session(id).await.map_err(|e| gone(&ApiError::from(e)))
    }
}

pub(super) fn gone(error: &ApiError) -> Error {
    if error.code == ErrorCode::NotFound { Error::Expired } else { failure(error.code) }
}

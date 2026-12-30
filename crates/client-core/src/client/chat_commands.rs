use std::sync::Arc;
use std::time::SystemTime;

use protocol::client::ApiError;
use protocol::client::chats::ChatRefusal;
use protocol::client::voice::VoiceClient;
use protocol::model::{ChatId, ClientRequestId};

use super::application::Scope;
use super::{Connection, Result, new_request_id};

/// Keep the request ID only for retries of one edit on the same authenticated hub and device.
pub(crate) struct DraftAttempt {
    scope: Arc<Scope>,
    request: ClientRequestId,
    started: SystemTime,
}

impl Connection {
    pub(crate) fn draft_request(&self, attempt: &mut Option<DraftAttempt>) -> Option<ClientRequestId> {
        let scope = &self.ready_application().ok()?.scope;
        let pending = attempt.get_or_insert_with(|| DraftAttempt {
            scope: scope.clone(),
            request: new_request_id(),
            started: SystemTime::now(),
        });
        (pending.scope == *scope && pending.started.elapsed().is_ok_and(|age| age < protocol::rpc::RETRY_WINDOW))
            .then(|| pending.request.clone())
    }

    pub(crate) fn edit_chat<C: From<rrpc::Client>, T: rrpc::Message>(
        &self,
        edit: impl FnOnce(C) -> rrpc::Command<std::result::Result<T, ChatRefusal>>,
    ) -> Result<T> {
        self.send(edit).wait()?.map_err(|e| ApiError::from(e).into())
    }

    pub(crate) fn end_conversation(&self, id: &ChatId) -> Result<()> {
        self.edit_chat(|api: VoiceClient| api.end(id.clone()))
    }
}

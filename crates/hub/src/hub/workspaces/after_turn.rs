use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::event::NoticeLevel;
use protocol::model::{Session, SessionId, Workspace, WorkspaceId};
use tokio::sync::oneshot;
use tracing::{Instrument as _, error};

use super::moving::Proved;
use crate::error::internal;
use crate::hub::Hub;
use crate::lifecycle::{Evidence, Input};
use crate::spans;
use crate::store::ArchiveAfterTurn;
use crate::store::operations::{Operation, Saved};

impl Hub {
    pub(in crate::hub) async fn request_archive(
        &self,
        caller: &Session,
        operation: Operation,
    ) -> Result<Saved, ApiError> {
        self.check_terminals(&caller.workspace_id)?;
        let caller = caller.clone();
        operation.run(self.committing(move |store| store.request_archive(&caller))).await
    }

    pub(in crate::hub) async fn cancel_archive_request(
        &self,
        caller: &Session,
        operation: Operation,
    ) -> Result<Saved, ApiError> {
        let caller = caller.clone();
        operation.run(self.committing(move |store| store.cancel_archive_request(&caller))).await
    }

    fn check_terminals(&self, id: &WorkspaceId) -> Result<(), ApiError> {
        if self.terminals.open_in(id) {
            return Err(ApiError::new(ErrorCode::Conflict, "a terminal is open in this workspace"));
        }
        Ok(())
    }

    /// The chat's task commits the claim with the end of the turn, then calls this. It can't wait, since the archive
    /// needs that task to stop the agent.
    pub(crate) fn archive_after_turn(self: &Arc<Self>, chat: SessionId, archive: ArchiveAfterTurn) {
        let (hub, span) = (Arc::clone(self), tracing::Span::current());
        tokio::spawn(
            async move {
                let reason = match archive {
                    ArchiveAfterTurn::Blocked(reason) => reason.to_owned(),
                    ArchiveAfterTurn::Claimed(id) => match hub.archive_claimed(id).await {
                        Ok(_) => return,
                        Err(e) => e.message,
                    },
                };
                hub.tell_chat_it_failed(&chat, format!("Couldn't archive this workspace.\n{reason}")).await;
            }
            .instrument(span),
        );
    }

    async fn tell_chat_it_failed(self: &Arc<Self>, chat: &SessionId, message: String) {
        let told = async {
            let chat = self.scheduled_session(chat).await?;
            chat.change(move |store, chat| store.log_notice(chat, NoticeLevel::Error, message)).await
        };
        if let Err(e) = told.await {
            error!(name: "archive.failure_untold", session_id = %chat, error = %e, "Couldn't tell a chat its workspace wasn't archived");
        }
    }

    async fn archive_claimed(self: &Arc<Self>, id: WorkspaceId) -> Result<Workspace, ApiError> {
        let owner = self.workspace_lifecycle(&id).await?;
        self.advance_workspace(&id, &owner, Input::Refresh).await?;
        // A terminal registers before checking that the workspace is ready. Now it can't open another.
        if let Err(e) = self.check_terminals(&id) {
            let claimed = owner.view().borrow().action();
            if let Some(action) = claimed {
                self.prove(&id, &owner, action, Proved::done(Evidence::Blocked)).await?;
            }
            return Err(e);
        }
        let (reply, answer) = oneshot::channel();
        tokio::spawn(self.clone().see_through(id.clone(), owner, Some(reply)).instrument(spans::workspace(&id)));
        answer.await.unwrap_or_else(|_| Err(internal("the task archiving a workspace ended without an answer")))
    }
}

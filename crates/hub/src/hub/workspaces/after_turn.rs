use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{Session, SessionId, WorkspaceId};
use tracing::error;

use crate::hub::Hub;
use crate::session::Origin;
use crate::store::operations::{Operation, Saved};
use crate::store::{ArchiveAfterTurn, Move};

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

    fn check_terminals(&self, id: &WorkspaceId) -> Result<(), ApiError> {
        if self.terminals.open_in(id) {
            return Err(ApiError::new(ErrorCode::Conflict, "a terminal is open in this workspace"));
        }
        Ok(())
    }

    /// Stopping the agent can need the very task recording this reply to read more of its events.
    pub(crate) fn archive_after_turn(self: &Arc<Self>, chat: SessionId, archive: ArchiveAfterTurn) {
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let reason = match archive {
                ArchiveAfterTurn::Blocked(reason) => reason.to_owned(),
                ArchiveAfterTurn::Started(workspace) => {
                    hub.notify(HubNotice::Workspace((*workspace).clone()));
                    // A terminal registers before checking that the workspace is ready. Now it can't open another.
                    if let Err(e) = hub.check_terminals(&workspace.id) {
                        hub.put_back(&workspace.id, Move::Archive, e).await.message
                    } else {
                        let Err(e) = hub.finish_archive(*workspace, false).await else { return };
                        e.message
                    }
                }
            };
            match hub.live_session(&chat).await {
                Ok(live) => {
                    let message = format!("Couldn't archive this workspace.\n{reason}");
                    let notice = EventBody::Notice { level: NoticeLevel::Error, message, subagent: None };
                    live.record_or_log(Origin::Hub, notice).await;
                }
                Err(e) => error!(
                    name: "archive.untold",
                    session_id = %chat,
                    error = %e,
                    "Couldn't tell the chat why its workspace couldn't be archived"
                ),
            }
        });
    }
}

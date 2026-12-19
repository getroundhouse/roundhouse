use protocol::client::ErrorCode;
use protocol::client::sessions::SessionRename;
use protocol::client::titles::{AcceptedTitle, Chats, RenameOutcome, Workspaces};
use protocol::client::workspaces::WorkspaceRename;
use protocol::model::{Title, TitleError};
use rrpc::{AtRevision, Context, Error, HandlerResult};

use super::lists::failure;
use super::rpc::Service;
use crate::store::TitleTarget;

impl Chats for Service {
    async fn rename(&self, cx: Context, request: SessionRename) -> HandlerResult<RenameOutcome> {
        self.rename_title(cx, TitleTarget::Chat(request.id), &request.title).await
    }
}

impl Workspaces for Service {
    async fn rename(&self, cx: Context, request: WorkspaceRename) -> HandlerResult<RenameOutcome> {
        self.rename_title(cx, TitleTarget::Workspace(request.id), &request.title).await
    }
}

impl Service {
    async fn rename_title(&self, cx: Context, target: TitleTarget, text: &str) -> HandlerResult<RenameOutcome> {
        self.access.authorize_registered().map_err(|e| failure(e.code))?;
        let title = match Title::typed(text) {
            Ok(title) => title,
            Err(TitleError::Empty) => return cx.reply(RenameOutcome::EmptyTitle),
            Err(TitleError::TooLong { most }) => {
                let maximum = u32::try_from(most).map_err(|_| Error::Internal)?;
                return cx.reply(RenameOutcome::TitleTooLong { maximum });
            }
        };
        let accepted = |revision| RenameOutcome::Renamed(AtRevision { value: AcceptedTitle(title.clone()), revision });
        self.limits.check_reply(cx.method(), &accepted(u64::MAX))?;
        match self.hub.rename_title(self.access.clone(), cx.deadline(), target, title.clone()).await {
            Ok(Some(rev)) => cx.reply(accepted(rev.get())),
            Ok(None) => Err(Error::Timeout),
            Err(e) if e.code == ErrorCode::NotFound => cx.reply(RenameOutcome::Missing),
            Err(e) => Err(failure(e.code)),
        }
    }
}

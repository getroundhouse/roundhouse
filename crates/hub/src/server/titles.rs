use protocol::client::sessions::SessionRename;
use protocol::client::titles::{Chats, RenameOutcome, Workspaces};
use protocol::client::workspaces::WorkspaceRename;
use protocol::model::Title;
use rrpc::{Context, Error, HandlerResult, Reply};

use super::lists::failure;
use super::rpc::Service;
use crate::store::{SavedTitle, TitleTarget};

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
        let title = Title::typed(text);
        if let Ok(title) = &title {
            let accepted = RenameOutcome::Renamed { title: title.clone() };
            self.limits.check_reply(cx.method(), &Reply::committed(accepted, u64::MAX))?;
        }
        let result = self
            .hub
            .rename_title(self.access.clone(), cx.operation()?, cx.deadline(), target, title.clone())
            .await
            .map_err(|e| failure(e.code))?
            .ok_or(Error::Timeout)?;
        match result {
            SavedTitle::Renamed(revision) => {
                let title = title.map_err(|_| Error::Unavailable)?;
                cx.committed(RenameOutcome::Renamed { title }, revision.get())
            }
            SavedTitle::Missing => cx.reply(RenameOutcome::Missing),
            SavedTitle::Empty => cx.reply(RenameOutcome::EmptyTitle),
            SavedTitle::TooLong(maximum) => cx.reply(RenameOutcome::TitleTooLong { maximum }),
        }
    }
}

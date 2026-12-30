//! Renames for [`client_core::Hub::send`] and [`client_core::Connection::send`].

use protocol::client::chats::{ChatRename, ChatsClient};
use protocol::client::titles::RenameRefusal;
use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
use protocol::model::{ChatId, WorkspaceId};
use rrpc::Command;

pub fn rename_workspace(
    id: &WorkspaceId,
    title: &str,
) -> impl FnOnce(WorkspacesClient) -> Command<Result<(), RenameRefusal>> + use<> {
    let request = WorkspaceRename { id: id.clone(), title: title.into() };
    |api| api.rename(request)
}

pub fn rename_chat(id: &ChatId, title: &str) -> impl FnOnce(ChatsClient) -> Command<Result<(), RenameRefusal>> + use<> {
    let request = ChatRename { id: id.clone(), title: title.into() };
    |api| api.rename(request)
}

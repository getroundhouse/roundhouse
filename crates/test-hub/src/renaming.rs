//! Renames for [`client_core::Hub::send`] and [`client_core::Connection::send`].

use protocol::client::sessions::SessionRename;
use protocol::client::titles::{ChatsClient, RenameOutcome};
use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
use protocol::model::{SessionId, WorkspaceId};
use rrpc::Command;

pub fn rename_workspace(
    id: &WorkspaceId,
    title: &str,
) -> impl FnOnce(WorkspacesClient) -> Command<RenameOutcome> + use<> {
    let request = WorkspaceRename { id: id.clone(), title: title.into() };
    |api| api.rename(request)
}

pub fn rename_chat(id: &SessionId, title: &str) -> impl FnOnce(ChatsClient) -> Command<RenameOutcome> + use<> {
    let request = SessionRename { id: id.clone(), title: title.into() };
    |api| api.rename(request)
}

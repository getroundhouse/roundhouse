use protocol::model::{Session, SessionStatus, Workspace, WorkspaceStatus};

pub fn waiting_on_you<'a>(chats: impl IntoIterator<Item = &'a Session>) -> bool {
    chats.into_iter().any(|chat| chat.is_open() && chat.status == SessionStatus::WaitingApproval)
}

/// An archived workspace's unread replies count again once it's back.
pub fn has_unread(workspace: &Workspace, chats: &[Session], unread: impl Fn(&Session) -> bool) -> bool {
    workspace.status != WorkspaceStatus::Archived && chats.iter().any(|c| c.is_open() && unread(c))
}

pub fn needs_a_look(workspace: &Workspace, chats: &[Session], unread: impl Fn(&Session) -> bool) -> bool {
    has_unread(workspace, chats, unread) || waiting_on_you(chats)
}

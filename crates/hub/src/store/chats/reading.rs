use protocol::model::{AgentKind, ChatId, WorkspaceId};
use protocol::prompt::ModelSelection;
use rusqlite::{Connection, OptionalExtension};

use super::super::{OneValue, Store, StoreError, lock};
use super::{ChatLogin, chat_login, chat_login_of, execution};

impl Store {
    pub(crate) fn chat_selection(&self, id: &ChatId) -> Result<ModelSelection, StoreError> {
        execution::selection_on(&lock(&self.reader), id)
    }

    pub(crate) fn chat_login(&self, id: &ChatId) -> Result<(AgentKind, ChatLogin), StoreError> {
        chat_login::login_on(&lock(&self.reader), id)
    }

    pub(crate) fn launch_for(
        &self,
        id: &ChatId,
        agent: protocol::model::AgentKind,
    ) -> Result<(WorkspaceId, ChatLogin), StoreError> {
        let mut conn = lock(&self.reader);
        let tx = conn.transaction()?;
        let workspace = workspace_of(&tx, id)?;
        let (kind, login) = chat_login::login_on(&tx, id)?;
        Ok((workspace, if kind == agent { login } else { ChatLogin::NoneYet }))
    }

    pub(crate) fn chat_account(&self, id: &ChatId) -> Result<Option<protocol::model::AccountId>, StoreError> {
        Ok(match chat_login_of(&lock(&self.reader), id)? {
            Some(ChatLogin::Hub(account)) => Some(account),
            _ => None,
        })
    }

    pub(crate) fn chat_workspace(&self, chat: &ChatId) -> Result<WorkspaceId, StoreError> {
        workspace_of(&lock(&self.reader), chat)
    }
}

pub(in crate::store) fn workspace_of(conn: &Connection, chat: &ChatId) -> Result<WorkspaceId, StoreError> {
    let query = "SELECT workspace_id FROM chats WHERE id = ?";
    let workspace = conn.query_row(query, [chat.as_str()], OneValue::read::<String>).optional()?;
    workspace.map(WorkspaceId::from).ok_or_else(|| StoreError::NotFound { kind: "chat", id: chat.to_string() })
}

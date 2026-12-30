//! What a chat's next launch opens.

use protocol::model::{AgentConversationId, AgentKind, ChatId};
use rusqlite::{Transaction, params};

use super::super::{StoreError, text_of};

/// The chat's next launch opens `conversation`, or one the agent names, with the same agent, login and settings.
pub(in crate::store) fn forget_conversation(
    tx: &Transaction<'_>,
    chat: &ChatId,
    conversation: Option<&AgentConversationId>,
) -> Result<(), StoreError> {
    tx.execute(
        "UPDATE chat_execution SET agent_session_id = ?, agent_opened = 0 WHERE chat_id = ?",
        params![conversation.map(AgentConversationId::as_str), chat.as_str()],
    )?;
    Ok(())
}

/// Its login goes with the old agent, and its next launch opens `conversation`, as [`forget_conversation`] says.
pub(in crate::store) fn change_agent(
    tx: &Transaction<'_>,
    chat: &ChatId,
    to: AgentKind,
    conversation: Option<&AgentConversationId>,
) -> Result<(), StoreError> {
    tx.execute(
        "UPDATE chat_execution SET agent = ?, account_id = NULL, account_source = NULL,
         placed_automatically = 0, needs_an_account = 0 WHERE chat_id = ?",
        params![text_of(&to), chat.as_str()],
    )?;
    forget_conversation(tx, chat, conversation)
}

pub(super) fn open_conversation(
    tx: &Transaction<'_>,
    chat: &ChatId,
    conversation: Option<&AgentConversationId>,
) -> Result<(), StoreError> {
    // Writing agent_opened advances the chat revision, even if only the private resume ID changed.
    tx.execute("UPDATE chat_execution SET agent_opened = 1 WHERE chat_id = ? AND NOT agent_opened", [chat.as_str()])?;
    if let Some(conversation) = conversation {
        tx.execute(
            "UPDATE chat_execution SET agent_session_id = ?1 WHERE chat_id = ?2 AND agent_session_id IS NOT ?1",
            params![conversation.as_str(), chat.as_str()],
        )?;
    }
    Ok(())
}

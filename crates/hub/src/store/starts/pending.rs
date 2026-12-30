//! What an agent's start of a workspace makes and sends, kept on the workspace's row in `start` until the prompt is
//! sent, which the hub alone reads.

use protocol::attachment::Attachment;
use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentKind, ChatId, ClientMessageId, FollowId, ModelName, WorkspaceId};
use protocol::prompt::SelectionOrigin;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::super::{OneValue, StoreError};

/// What an agent's start makes once its workspace is ready, and sends once its setup has ended.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PendingStart {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub follow_chat: bool,
    /// Keep the original for the first chat even if the workspace is renamed during setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_title: Option<String>,
    /// The asking chat's follow of the start, which the prompt is sent under.
    pub follow: FollowId,
    pub prompt: String,
    /// The files the prompt carries, whose bytes wait in the start's folder until the prompt is sent, when they
    /// become its chat's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    pub agent: AgentKind,
    /// `None` for the agent's default, as for each setting below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SelectionOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ModeChoice>,
    /// The chat made for it, once it's recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "session")]
    pub chat: Option<ChatId>,
}

impl PendingStart {
    /// What its prompt is sent and recorded under, so the commit that records its agent taking it finds the follow.
    pub fn prompt_id(&self) -> ClientMessageId {
        prompt_id(&self.follow)
    }
}

const PROMPT_ID: &str = "start:";

/// What the prompt of the start `follow` follows is sent and recorded under.
pub(super) fn prompt_id(follow: &FollowId) -> ClientMessageId {
    ClientMessageId::from(format!("{PROMPT_ID}{follow}"))
}

/// The follow a start's prompt was sent for, from the prompt's ID.
pub(super) fn follow_of(prompt_id: &str) -> Option<FollowId> {
    prompt_id.strip_prefix(PROMPT_ID).map(FollowId::from)
}

/// The workspace's, on `conn`, while its prompt hasn't been sent.
pub(in crate::store) fn pending_on(
    conn: &Connection,
    workspace: &WorkspaceId,
) -> Result<Option<PendingStart>, StoreError> {
    let kept: Option<Option<String>> =
        conn.query_row("SELECT start FROM workspaces WHERE id = ?", [workspace.as_str()], OneValue::read).optional()?;
    Ok(kept.flatten().map(|json| serde_json::from_str(&json)).transpose()?)
}

/// Keeps `start` as the workspace's, or with `None`, clears it, on `conn`.
pub(super) fn set_pending_on(
    conn: &Connection,
    workspace: &WorkspaceId,
    start: Option<&PendingStart>,
) -> Result<(), StoreError> {
    let json = start.map(serde_json::to_string).transpose()?;
    conn.execute("UPDATE workspaces SET start = ? WHERE id = ?", params![json, workspace.as_str()])?;
    Ok(())
}

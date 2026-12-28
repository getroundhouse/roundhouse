use protocol::capability::settings::Settings;
use protocol::event::{AgentTask, EventBody, TurnOutcome};
use protocol::model::{AgentKind, AgentSessionId, Interaction, RunId, Seq, SessionId, SessionStatus};
use rusqlite::{Transaction, params};

use super::super::{StoreError, seq_column, text_of};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusChange {
    pub status: SessionStatus,
    pub turn: TurnEdge,
    /// If the event changes that.
    pub background_tasks: Option<Vec<AgentTask>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnEdge {
    /// Its time becomes when the newest turn started.
    Starts,
    /// It becomes the session's newest reply, which ended as it says, if it says.
    Ends(Option<TurnOutcome>),
    /// Such as the agent stopping to ask, or going away mid-turn.
    #[default]
    Neither,
}

impl From<SessionStatus> for StatusChange {
    fn from(status: SessionStatus) -> Self {
        Self { status, turn: TurnEdge::Neither, background_tasks: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionChange {
    pub timing: Option<protocol::event::EventTiming>,
    /// Facts about a turn that the end event alone cannot supply.
    pub stopped_by: Option<protocol::model::StoppedBy>,
    pub request_error: Option<String>,
    pub status: Option<StatusChange>,
    pub queue_held: Option<bool>,
    /// The number is the last recorded from that worker.
    pub recorded: Option<(RunId, u64)>,
    pub initialized: Option<Initialized>,
    pub fresh: Option<FreshConversation>,
    /// What the current run claims, which the record holds until it exits.
    pub claims: Option<protocol::model::RunCapabilities>,
    /// Conversation mode turned on, with the conversation on its device, or typing again, as a prompt they type says.
    pub interaction: Option<Interaction>,
    /// The settings the next launch starts with: what the person changed, or the approval mode the current run said
    /// it's in where that's another than the record's. What it leaves `None` stays as it is.
    pub settings: Option<Settings>,
    /// A rename submitted with the settings. Both take effect together.
    pub title: Option<protocol::model::Title>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshConversation {
    /// Only changing agents replaces the login and settings.
    pub new_agent: Option<Box<AgentChange>>,
    pub id: Option<AgentSessionId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChange {
    pub from: AgentKind,
    pub to: AgentKind,
    pub from_name: String,
    pub to_name: String,
    pub history: protocol::capability::conversation::HistoryFormat,
}

impl AgentChange {
    pub(crate) fn event(&self) -> EventBody {
        EventBody::AgentChanged {
            from: self.from,
            to: self.to,
            from_name: self.from_name.clone(),
            to_name: self.to_name.clone(),
            history: self.history,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Initialized {
    pub conversation: Option<protocol::model::AgentSessionId>,
}

impl SessionChange {
    /// Whether nothing on the record changes. Which number from its worker it has recorded isn't counted.
    pub fn is_none(&self) -> bool {
        self.status.is_none()
            && self.queue_held.is_none()
            && self.initialized.is_none()
            && self.fresh.is_none()
            && self.claims.is_none()
            && self.interaction.is_none()
            && self.settings.is_none()
            && self.title.is_none()
    }
}

impl From<StatusChange> for SessionChange {
    fn from(status: StatusChange) -> Self {
        Self { status: Some(status), ..Self::default() }
    }
}

impl From<SessionStatus> for SessionChange {
    fn from(status: SessionStatus) -> Self {
        StatusChange::from(status).into()
    }
}

/// Applies `change` to the session's record, in the transaction that records the event.
pub(super) fn change_session(
    tx: &Transaction<'_>,
    session_id: &SessionId,
    seq: Seq,
    ts_ms: i64,
    change: SessionChange,
    body: &EventBody,
) -> Result<(), StoreError> {
    let id = session_id.as_str();
    tx.execute("UPDATE chats SET last_seq = ?, updated_at_ms = ? WHERE id = ?", params![seq_column(seq), ts_ms, id])?;
    change_conversation(tx, id, change.fresh, change.initialized)?;
    if let Some(claims) = change.claims {
        super::super::claims::set_claims(tx, session_id, &claims)?;
    }
    match change.interaction {
        Some(Interaction::Conversation { device }) => {
            tx.execute("UPDATE chats SET conversation = ? WHERE id = ?", params![serde_json::to_string(&device)?, id])?;
        }
        // Only while it's on, so a prompt typed in a chat that's typing anyway doesn't move the record's revision.
        Some(Interaction::Typing) => {
            tx.execute("UPDATE chats SET conversation = NULL WHERE id = ? AND conversation IS NOT NULL", [id])?;
        }
        Some(Interaction::Unknown) | None => {}
    }
    if let Some(settings) = change.settings {
        let configuring = matches!(body, EventBody::AgentMode { .. });
        super::super::sessions::set_settings(tx, session_id, &settings, change.title.as_ref(), configuring)?;
    }
    if let Some(held) = change.queue_held {
        tx.execute("UPDATE chats SET queue_held = ? WHERE id = ?", params![held, id])?;
    }
    if let Some((run, through)) = change.recorded {
        tx.execute(
            "UPDATE chat_execution SET recorded_run = ?, recorded_through = ? WHERE chat_id = ?",
            params![run.get().cast_signed(), through.cast_signed(), id],
        )?;
    }
    // Even one the agent drops, so pressing Retry uses it up.
    if matches!(body, EventBody::UserPrompt { .. } | EventBody::AgentChanged { .. } | EventBody::CompactionAsked { .. })
    {
        tx.execute("UPDATE chats SET retry_seq = NULL WHERE id = ? AND retry_seq IS NOT NULL", [id])?;
    }
    let Some(StatusChange { status, turn, background_tasks }) = change.status else { return Ok(()) };
    if let Some(tasks) = background_tasks {
        tx.execute("UPDATE chats SET background_tasks = ? WHERE id = ?", params![serde_json::to_string(&tasks)?, id])?;
    }
    let status = text_of(&status);
    match turn {
        TurnEdge::Starts => {
            let start = "UPDATE chats SET status = ?, turn_started_at_ms = ?, retry_seq = NULL WHERE id = ?";
            tx.execute(start, params![status, ts_ms, id])?
        }
        TurnEdge::Ends(outcome) => {
            let on_request =
                matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Error, request_failed: true, .. });
            tx.execute(
                "UPDATE chats SET status = ?1, reply_seq = ?2, reply_outcome = ?3, retry_seq = CASE WHEN ?4 THEN
                     (SELECT max(seq) FROM events WHERE session_id = ?5 AND kind = 'request_failed'
                      AND subagent IS NULL AND seq > chats.reply_seq) END
                 WHERE id = ?5",
                params![status, seq_column(seq), outcome.as_ref().map(text_of), on_request, id],
            )?
        }
        TurnEdge::Neither => tx.execute("UPDATE chats SET status = ? WHERE id = ?", params![status, id])?,
    };
    Ok(())
}

fn change_conversation(
    tx: &Transaction<'_>,
    id: &str,
    fresh: Option<FreshConversation>,
    initialized: Option<Initialized>,
) -> Result<(), StoreError> {
    if let Some(fresh) = fresh {
        if let Some(agent) = fresh.new_agent {
            tx.execute(
                "UPDATE chat_execution SET agent = ?, account_id = NULL, account_source = NULL,
                 placed_automatically = 0, needs_an_account = 0 WHERE chat_id = ?",
                params![text_of(&agent.to), id],
            )?;
        }
        tx.execute(
            "UPDATE chat_execution SET agent_session_id = ?, agent_opened = 0, agent_capabilities = NULL,
             recorded_run = NULL, recorded_through = NULL WHERE chat_id = ?",
            params![fresh.id.as_ref().map(AgentSessionId::as_str), id],
        )?;
    }
    if let Some(init) = initialized {
        // Writing agent_opened advances the chat revision, even if only the private resume ID changed.
        tx.execute("UPDATE chat_execution SET agent_opened = 1 WHERE chat_id = ? AND NOT agent_opened", [id])?;
        if let Some(conversation) = init.conversation {
            tx.execute(
                "UPDATE chat_execution SET agent_session_id = ?1 WHERE chat_id = ?2 AND agent_session_id IS NOT ?1",
                params![conversation.as_str(), id],
            )?;
        }
    }
    Ok(())
}

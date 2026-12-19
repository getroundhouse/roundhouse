//! Only the person's own activity moves their chat, workspace and account in order of last use.

use protocol::event::EventBody;
use protocol::model::{Account, ClientMessageId, RunId, SessionId};
use protocol::prompt::PromptFrom;
use rusqlite::{Connection, params};

use super::StoreError;
use super::accounts::used_by_session;
use super::queue::take_out_on;

/// Their own prompt, or an answer they decided rather than the hub's settings. Only the hub records them, so one with a
/// run came from the agent, and a prompt taken out of the queue as it's recorded was counted when it was queued.
fn sent_by_the_person(body: &EventBody) -> bool {
    matches!(
        body,
        EventBody::UserPrompt { from: PromptFrom::Person | PromptFrom::FreshContext, .. }
            | EventBody::ApprovalResolved { decision: Some(_), by_setting: false, .. }
    )
}

/// Their prompt, or the hub telling the agent their answer to a proposal, which is their act too. News of a follow is
/// the hub's, and a brief is another chat's agent's, neither of which moves anything of when they were last active.
pub(super) fn queued_by_the_person(from: &PromptFrom) -> bool {
    match from {
        PromptFrom::Person | PromptFrom::FreshContext => true,
        PromptFrom::QuestionReply { reply, .. } => reply.by.is_none(),
        PromptFrom::ProposalResponse { by, .. } => by.is_none(),
        PromptFrom::Follow { .. } | PromptFrom::Session { .. } | PromptFrom::Unknown => false,
    }
}

pub(super) struct Sent {
    pub(super) dequeued: bool,
    pub(super) by_the_person: bool,
    /// When sending it changed when the account was last used.
    pub(super) account: Option<Account>,
}

/// Both in the event's commit.
pub(super) fn note_sent(
    tx: &Connection,
    session_id: &SessionId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
    client_msg_id: Option<&ClientMessageId>,
) -> Result<Sent, StoreError> {
    let dequeued = match (body, client_msg_id) {
        (EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. }, Some(client_msg_id)) => {
            take_out_on(tx, session_id, client_msg_id)?.is_some()
        }
        _ => false,
    };
    let by_the_person = run.is_none() && !dequeued && sent_by_the_person(body);
    let account = if by_the_person { note_active(tx, session_id, ts_ms)? } else { None };
    Ok(Sent { dequeued, by_the_person, account })
}

/// Notes the person as active at `at_ms` on the session's record, its workspace's, and its account's, as
/// `used_by_session` says, in the transaction that records what they sent. Gives back the account's record when that
/// changed it.
pub(super) fn note_active(conn: &Connection, id: &SessionId, at_ms: i64) -> Result<Option<Account>, StoreError> {
    conn.execute("UPDATE sessions SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
    conn.execute(
        "UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = (SELECT workspace_id FROM sessions WHERE id = ?2)",
        params![at_ms, id.as_str()],
    )?;
    Ok(used_by_session(conn, id)?)
}

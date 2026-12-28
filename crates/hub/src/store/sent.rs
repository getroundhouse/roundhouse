//! Only the person's own activity moves their chat, workspace and account in order of last use.

use protocol::event::EventBody;
use protocol::model::{Account, RunId, SessionId};
use protocol::prompt::PromptFrom;
use rusqlite::{Connection, params};

use super::StoreError;
use super::accounts::used_by_session;

/// A prompt counts as they submit it, which can be long before it's in the log.
fn sent_by_the_person(body: &EventBody) -> bool {
    matches!(body, EventBody::ApprovalResolved { decision: Some(_), by_setting: false, .. })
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
    pub(super) by_the_person: bool,
    /// When sending it changed when the account was last used.
    pub(super) account: Option<Account>,
}

pub(super) fn note_sent(
    tx: &Connection,
    session_id: &SessionId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
) -> Result<Sent, StoreError> {
    let by_the_person = run.is_none() && sent_by_the_person(body);
    let account = if by_the_person { note_active(tx, session_id, ts_ms)? } else { None };
    Ok(Sent { by_the_person, account })
}

/// Notes the person as active at `at_ms` on the session's record, its workspace's, and its account's, as
/// `used_by_session` says, in the transaction that records what they sent. Gives back the account's record when that
/// changed it.
pub(super) fn note_active(conn: &Connection, id: &SessionId, at_ms: i64) -> Result<Option<Account>, StoreError> {
    conn.execute("UPDATE chats SET user_active_at_ms = ?1 WHERE id = ?2", params![at_ms, id.as_str()])?;
    conn.execute(
        "UPDATE workspaces SET user_active_at_ms = ?1 WHERE id = (SELECT workspace_id FROM chats WHERE id = ?2)",
        params![at_ms, id.as_str()],
    )?;
    Ok(used_by_session(conn, id)?)
}

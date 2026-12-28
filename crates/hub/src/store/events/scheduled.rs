use protocol::event::EventBody;
use protocol::model::{ClientMessageId, RunId, Seq, SessionId};
use protocol::worker::sessions::{OpenedConversation, Said};
use rusqlite::Transaction;

use super::super::StoreError;
use super::super::scheduling::Commit;
use super::change::open_conversation;
use super::recording::{Recording, append_in, insert_event};

/// Logs an event and all that follows from it, but for what the scheduler decides.
pub(in crate::store) fn insert_scheduled(
    tx: &Commit<'_>,
    session: &SessionId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
    prompt: Option<&ClientMessageId>,
) -> Result<Seq, StoreError> {
    append(tx, session, Recording { ts_ms, run, body, raw: None, client_msg_id: prompt, timing: None })
}

/// `body` is what the hub makes of what was `said`.
pub(in crate::store) fn insert_said(
    tx: &Commit<'_>,
    session: &SessionId,
    ts_ms: i64,
    run: RunId,
    body: &EventBody,
    said: &Said,
) -> Result<Seq, StoreError> {
    let (raw, timing) = (said.raw.as_deref(), said.timing);
    append(tx, session, Recording { ts_ms, run: Some(run), body, raw, client_msg_id: None, timing })
}

fn append(tx: &Commit<'_>, session: &SessionId, recording: Recording<'_>) -> Result<Seq, StoreError> {
    let appended = append_in(tx, session, recording)?;
    let seq = appended.event.seq;
    tx.logged(appended);
    Ok(seq)
}

/// Only the log entry, for a migration, which puts right by itself what the entry would have changed.
pub(in crate::store) fn insert_migrated(
    tx: &Transaction<'_>,
    session: &SessionId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
    prompt: Option<&ClientMessageId>,
) -> Result<Seq, StoreError> {
    let recording = Recording { ts_ms, run, body, raw: None, client_msg_id: prompt, timing: None };
    Ok(insert_event(tx, session, recording)?.seq)
}

/// With what the chat's next launch resumes, which only its `current` run can change.
pub(in crate::store) fn insert_opened(
    tx: &Commit<'_>,
    session: &SessionId,
    ts_ms: i64,
    run: RunId,
    opened: &OpenedConversation,
    current: bool,
) -> Result<(), StoreError> {
    let OpenedConversation { id, launch_only, recovered, model, cwd, mode, agent_version } = opened.clone();
    if current {
        open_conversation(tx, session, id.as_ref())?;
    }
    let recovered = recovered && current;
    let body = EventBody::AgentInit { launch_only, recovered, agent_session_id: id, model, cwd, mode, agent_version };
    insert_scheduled(tx, session, ts_ms, Some(run), &body, None).map(drop)
}

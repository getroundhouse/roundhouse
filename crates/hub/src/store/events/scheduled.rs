use protocol::event::EventBody;
use protocol::model::{ChatId, ClientMessageId, RunId, Seq};
use protocol::worker::executions::{OpenedConversation, Said};
use rusqlite::Transaction;

use super::super::StoreError;
use super::super::scheduling::Commit;
use super::change::open_conversation;
use super::recording::{Recording, append_in, insert_event};

/// Logs an event and all that follows from it, but for what the scheduler decides.
pub(in crate::store) fn insert_scheduled(
    tx: &Commit<'_>,
    chat: &ChatId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
    prompt: Option<&ClientMessageId>,
) -> Result<Seq, StoreError> {
    append(tx, chat, Recording { ts_ms, run, body, raw: None, client_msg_id: prompt, timing: None })
}

/// `body` is what the hub makes of what was `said`.
pub(in crate::store) fn insert_said(
    tx: &Commit<'_>,
    chat: &ChatId,
    ts_ms: i64,
    run: RunId,
    body: &EventBody,
    said: &Said,
) -> Result<Seq, StoreError> {
    let (raw, timing) = (said.raw.as_deref(), said.timing);
    append(tx, chat, Recording { ts_ms, run: Some(run), body, raw, client_msg_id: None, timing })
}

fn append(tx: &Commit<'_>, chat: &ChatId, recording: Recording<'_>) -> Result<Seq, StoreError> {
    let appended = append_in(tx, chat, recording)?;
    let seq = appended.event.seq;
    tx.logged(appended);
    Ok(seq)
}

/// Only the log entry, for a migration, which puts right by itself what the entry would have changed.
pub(in crate::store) fn insert_migrated(
    tx: &Transaction<'_>,
    chat: &ChatId,
    ts_ms: i64,
    run: Option<RunId>,
    body: &EventBody,
    prompt: Option<&ClientMessageId>,
) -> Result<Seq, StoreError> {
    let recording = Recording { ts_ms, run, body, raw: None, client_msg_id: prompt, timing: None };
    Ok(insert_event(tx, chat, recording)?.seq)
}

/// With what the chat's next launch resumes, which only its `current` run can change.
pub(in crate::store) fn insert_opened(
    tx: &Commit<'_>,
    chat: &ChatId,
    ts_ms: i64,
    run: RunId,
    opened: &OpenedConversation,
    current: bool,
) -> Result<(), StoreError> {
    let OpenedConversation { id, launch_only, recovered, model, cwd, mode, agent_version } = opened.clone();
    if current {
        open_conversation(tx, chat, id.as_ref())?;
    }
    let recovered = recovered && current;
    let body =
        EventBody::AgentInit { launch_only, recovered, agent_conversation_id: id, model, cwd, mode, agent_version };
    insert_scheduled(tx, chat, ts_ms, Some(run), &body, None).map(drop)
}

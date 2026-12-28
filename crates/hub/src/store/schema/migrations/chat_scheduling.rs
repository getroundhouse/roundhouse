//! Chats from before the scheduler start again under it once. Their agents end with this update, so nothing they had
//! can still arrive, and nothing here sends a prompt.

use protocol::event::{EventBody, ExitReason, NoticeLevel};
use protocol::model::{ClientMessageId, OpenApproval, Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};

use crate::store::events::insert_migrated;
use crate::store::{ByColumn, Columns, StoreError, cancelled_approval, columns, now_ms, required_json_at, seq_column};

columns! {
    struct ChatColumns {
        id, queued, untaken, open_approvals,
        at_work = "status IN ('running', 'waiting_approval', 'background')",
        selection = "json_object('agent', agent, 'model', model, 'effort', effort, 'speed', speed)",
    }
}

columns! { struct FollowColumns { session_id, number } }

columns! { struct SentColumns { id = "client_msg_id", body } }

struct Chat {
    id: SessionId,
    queued: Vec<Map<String, Value>>,
    untaken: Vec<Seq>,
    open_approvals: Vec<OpenApproval>,
    at_work: bool,
    selection: Value,
}

struct Record<'a> {
    id: &'a str,
    prompt: Map<String, Value>,
    from: Value,
    origin: &'a str,
    compaction: Option<Value>,
    intent: &'static str,
    disposition: Value,
    logged: Option<Seq>,
}

pub(super) fn install(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(include_str!("chat_scheduling.sql"))?;
    let now = now_ms();
    for chat in chats_with_work(tx)? {
        chat.end_run(tx, now)?;
        chat.keep_untaken(tx, now)?;
        chat.move_queue(tx, now)?;
    }
    say_waits_ended(tx, now)?;
    tx.execute_batch(include_str!("chat_scheduling_ended.sql"))?;
    Ok(())
}

fn chats_with_work(tx: &Transaction<'_>) -> Result<Vec<Chat>, StoreError> {
    let c = ChatColumns::at(0);
    let query = format!(
        "SELECT {} FROM chats JOIN chat_execution ON chat_id = id
         WHERE queued <> '[]' OR untaken <> '[]' OR open_approvals <> '[]'
             OR status IN ('running', 'waiting_approval', 'background')",
        ChatColumns::LIST
    );
    let mut statement = tx.prepare(&query)?;
    let chats = statement.query_map([], |row| {
        Ok(Chat {
            id: row.at::<String>(c.id)?.into(),
            queued: required_json_at(row, c.queued)?,
            untaken: required_json_at(row, c.untaken)?,
            open_approvals: required_json_at(row, c.open_approvals)?,
            at_work: row.at(c.at_work)?,
            selection: required_json_at(row, c.selection)?,
        })
    })?;
    Ok(chats.collect::<rusqlite::Result<_>>()?)
}

impl Chat {
    fn end_run(&self, tx: &Transaction<'_>, now: i64) -> Result<(), StoreError> {
        for approval in &self.open_approvals {
            let cancelled = cancelled_approval(approval.approval_id.clone());
            insert_migrated(tx, &self.id, now, None, &cancelled, None)?;
        }
        if self.at_work {
            let (reason, stderr_tail) = (ExitReason::HubRestart, Vec::new());
            let exited = EventBody::AgentExited { reason, code: None, signal: None, stderr_tail };
            insert_migrated(tx, &self.id, now, None, &exited, None)?;
        }
        Ok(())
    }

    /// Its agent may have acted on any of these, whether or not the hub heard. A compaction leaves only its request in
    /// the log.
    fn keep_untaken(&self, tx: &Transaction<'_>, now: i64) -> Result<(), StoreError> {
        let c = SentColumns::at(0);
        let query = format!(
            "SELECT {} FROM events WHERE session_id = ? AND seq = ? AND kind = 'user_prompt'",
            SentColumns::LIST
        );
        let mut statement = tx.prepare_cached(&query)?;
        for &seq in &self.untaken {
            let sent = statement
                .query_row(params![self.id.as_str(), seq_column(seq)], |row| {
                    Ok((row.at::<Option<String>>(c.id)?, required_json_at::<Map<String, Value>>(row, c.body)?))
                })
                .optional()?;
            let Some((id, mut prompt)) = sent else { continue };
            // Older clients sent no ID.
            let id = id.unwrap_or_else(|| format!("logged:{seq}"));
            for field in ["type", "client_msg_id"] {
                prompt.remove(field);
            }
            let from = author(&mut prompt);
            let origin = origin_of(None, &from);
            let cause = "Roundhouse was updated before the agent confirmed this prompt";
            self.insert(tx, Record {
                id: &id,
                prompt,
                from,
                origin,
                compaction: None,
                intent: "immediate",
                disposition: json!({"state": "ended", "how": {"failed": {"failed": "unconfirmed", "cause": cause}}}),
                logged: Some(seq),
            })?;
            end_start(tx, &id, now)?;
        }
        Ok(())
    }

    /// The old queue also held prompts that were to go at once. Those stay in the log as never sent.
    fn move_queue(&self, tx: &Transaction<'_>, now: i64) -> Result<(), StoreError> {
        let mut kept = Vec::new();
        for queued in &self.queued {
            let mut prompt = queued.clone();
            let id = prompt.remove("client_msg_id");
            let id = id.as_ref().and_then(Value::as_str).unwrap_or_default();
            let intent = prompt.remove("intent");
            let compaction = prompt.remove("compaction");
            let from = author(&mut prompt);
            let origin = origin_of(intent.as_ref(), &from);
            if compaction.is_some() || !goes_at_once(intent.as_ref(), &from, &prompt) {
                let (intent, disposition) = ("separate_turn", json!({"state": "queued"}));
                self.insert(tx, Record { id, prompt, from, origin, compaction, intent, disposition, logged: None })?;
                kept.push(queued);
                continue;
            }
            let client_msg_id = ClientMessageId::from(id);
            let sent = EventBody::UserPrompt {
                client_msg_id: Some(client_msg_id.clone()),
                prompt: serde_json::from_value::<Prompt<_>>(Value::Object(prompt.clone()))?,
                from: serde_json::from_value::<PromptFrom>(from.clone())?,
            };
            let logged = insert_migrated(tx, &self.id, now, None, &sent, Some(&client_msg_id))?;
            insert_migrated(tx, &self.id, now, None, &EventBody::PromptDropped { prompt: logged }, None)?;
            self.reopen(tx, &from, logged, now)?;
            let disposition = json!({"state": "ended", "how": {"withdrawn": "not_delivered"}});
            let intent = "immediate";
            self.insert(
                tx,
                Record { id, prompt, from, origin, compaction, intent, disposition, logged: Some(logged) },
            )?;
            end_start(tx, id, now)?;
        }
        if kept.len() < self.queued.len() {
            // What's kept can follow from what was withdrawn, so a person decides whether it still goes.
            tx.execute(
                r#"INSERT OR IGNORE INTO scheduled_sessions (session_id, control) VALUES (?, '{"state":"stopped"}')"#,
                [self.id.as_str()],
            )?;
            let kept = serde_json::to_string(&kept)?;
            tx.execute("UPDATE chats SET queued = ? WHERE id = ?", params![kept, self.id.as_str()])?;
        }
        Ok(())
    }

    /// What an undelivered answer was to waits for one again, with a question's answers as its draft unless its chat is
    /// closed.
    fn reopen(&self, tx: &Transaction<'_>, from: &Value, prompt: Seq, now: i64) -> Result<(), StoreError> {
        tx.execute(
            "UPDATE chat_questions SET replied = ?1, dropped = 1, draft_typed_at_ms = ?3,
                 draft = CASE WHEN (SELECT closed_at_ms FROM chats WHERE id = ?4) IS NULL THEN ?2 END
             WHERE session_id = ?4 AND question_id = ?5 AND (replied IS NULL OR dropped)",
            params![
                seq_column(prompt),
                from.pointer("/reply/answers").map(Value::to_string),
                now,
                self.id.as_str(),
                from["question_id"].as_str(),
            ],
        )?;
        tx.execute(
            "UPDATE proposal_revisions SET undelivered_response = response, response = NULL, response_request = NULL
             WHERE proposal_id = ? AND number = ? AND response IS NOT NULL",
            params![from["proposal"].as_str(), from["revision"].as_i64()],
        )?;
        Ok(())
    }

    fn insert(&self, tx: &Transaction<'_>, record: Record<'_>) -> Result<(), StoreError> {
        let Record { id, mut prompt, from, origin, compaction, intent, disposition, logged } = record;
        prompt.entry("selection").or_insert_with(|| self.selection.clone());
        tx.prepare_cached(
            "INSERT INTO scheduled_prompts
                 (session_id, id, position, prompt, source, origin, compaction, intent, disposition, logged)
             VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM scheduled_prompts WHERE session_id = ?1),
                 ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?
        .execute(params![
            self.id.as_str(),
            id,
            Value::Object(prompt).to_string(),
            from.to_string(),
            origin,
            compaction.map(|compaction| compaction.to_string()),
            intent,
            disposition.to_string(),
            logged.map(seq_column),
        ])?;
        Ok(())
    }
}

/// The person's prompts were stored without one.
fn author(prompt: &mut Map<String, Value>) -> Value {
    prompt.remove("from").unwrap_or_else(|| json!({"from": "person"}))
}

/// Who brought its files.
fn origin_of<'a>(intent: Option<&'a Value>, from: &Value) -> &'a str {
    if let Some(intent) = intent {
        return intent["origin"].as_str().unwrap_or("unknown");
    }
    match from["from"].as_str() {
        Some("person" | "fresh_context") => "person",
        Some("session") => "chat",
        Some("question_reply" | "proposal_response" | "follow") => "hub",
        _ => "unknown",
    }
}

/// The author can change with an edit, so it only answers for prompts queued before the queue recorded their timing.
fn goes_at_once(intent: Option<&Value>, from: &Value, prompt: &Map<String, Value>) -> bool {
    if let Some(intent) = intent {
        return intent["delivery"] == "steer";
    }
    match from["from"].as_str() {
        Some("question_reply" | "proposal_response" | "follow") => true,
        Some("session") => prompt.get("separate_turn") != Some(&Value::Bool(true)),
        _ => false,
    }
}

/// The chat that asked for a start would otherwise follow a prompt that can't settle any more.
fn end_start(tx: &Transaction<'_>, prompt: &str, now: i64) -> Result<(), StoreError> {
    if let Some(follow) = prompt.strip_prefix("start:") {
        tx.execute(
            "UPDATE follows SET ended_at_ms = ?, ended = 'prompt_not_taken'
             WHERE id = ? AND kind = 'start' AND ended_at_ms IS NULL",
            params![now, follow],
        )?;
    }
    Ok(())
}

/// Before the follows end, so each chat says which of its waits did.
fn say_waits_ended(tx: &Transaction<'_>, now: i64) -> Result<(), StoreError> {
    let c = FollowColumns::at(0);
    let query = format!(
        "SELECT {} FROM follows WHERE ended_at_ms IS NULL AND kind = 'pull_requests'
             AND (told_by = 'task' OR session_id IN (SELECT session_id FROM scheduled_sessions))
         ORDER BY started_at_ms, id",
        FollowColumns::LIST
    );
    let waits = tx
        .prepare(&query)?
        .query_map([], |row| Ok((SessionId::from(row.at::<String>(c.session_id)?), row.at::<i64>(c.number)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (chat, number) in waits {
        let message =
            format!("Updating Roundhouse ended this chat’s wait on #{number}. Ask the agent to follow it again.");
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message, subagent: None };
        insert_migrated(tx, &chat, now, None, &notice, None)?;
    }
    Ok(())
}

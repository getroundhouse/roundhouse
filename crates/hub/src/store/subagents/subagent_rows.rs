use protocol::event::{ChatEvent, EventBody};
use protocol::model::{ChatId, ModelName, Rev, Subagent, SubagentId, SubagentStatus, TouchedSubagents};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};

use super::super::{
    ByColumn, Column, Columns, OneValue, Store, StoreError, columns, json_at, lock, rev_of, text_at, text_of,
};
#[cfg(any(test, feature = "testing"))]
use super::super::{Fact, chats::workspace_of};
use super::last_words::repeated_by;

columns! {
    struct SubagentColumns {
        session_id, call, kind, description, prompt, in_background, status, started_at_ms, ended_at_ms, calls, report,
        rev, model, context_tokens, id, lately, report_repeats,
    }
}

impl Store {
    #[cfg(any(test, feature = "testing"))]
    pub fn get_subagent(&self, chat_id: &ChatId, subagent: &SubagentId) -> Result<Option<Subagent>, StoreError> {
        let conn = lock(&self.reader);
        let sql = format!("SELECT {} FROM subagents WHERE session_id = ? AND id = ?", SubagentColumns::LIST);
        Ok(conn.query_row(&sql, params![chat_id.as_str(), subagent.as_str()], subagent_from_row).optional()?)
    }

    /// The one with that ID, or else the one the call it names started, since a client names a subagent by its call
    /// until it has the subagent's record. One that names neither is taken as it is, and reads no events.
    pub fn subagent_named(&self, chat_id: &ChatId, named: &SubagentId) -> Result<SubagentId, StoreError> {
        Ok(self.recorded_subagent(chat_id, named)?.unwrap_or_else(|| named.clone()))
    }

    pub fn recorded_subagent(&self, chat_id: &ChatId, named: &SubagentId) -> Result<Option<SubagentId>, StoreError> {
        Ok(Self::recorded_child(&lock(&self.reader), chat_id, named)?)
    }

    pub(in crate::store) fn recorded_child(
        conn: &Connection,
        chat_id: &ChatId,
        named: &SubagentId,
    ) -> rusqlite::Result<Option<SubagentId>> {
        let sql = "SELECT id FROM subagents WHERE session_id = ?1 AND (id = ?2 OR call = ?2) ORDER BY id = ?2 DESC";
        let found = conn.query_row(sql, params![chat_id.as_str(), named.as_str()], OneValue::read::<String>);
        Ok(found.optional()?.map(SubagentId::from))
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_subagent(&self, subagent: &Subagent) -> Result<Subagent, StoreError> {
        let workspace = {
            let conn = lock(&self.writer);
            match self.get_subagent(&subagent.chat_id, &subagent.id)? {
                Some(was) => update(&conn, &was, subagent)?,
                None => insert(&conn, subagent)?,
            }
            workspace_of(&conn, &subagent.chat_id)?
        };
        self.chat_changed(&subagent.chat_id, &workspace, &[Fact::Subagents]);
        self.get_subagent(&subagent.chat_id, &subagent.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "subagent", id: subagent.id.to_string() })
    }
}

/// Oldest first. Only those changed since `after`, if it's given.
pub(in crate::store) fn subagents_of(
    conn: &Connection,
    chat_id: &ChatId,
    after: Option<Rev>,
) -> Result<Vec<Subagent>, StoreError> {
    let sql = format!(
        "SELECT {} FROM subagents WHERE session_id = ?1 AND (?2 IS NULL OR rev > ?2) ORDER BY started_at_ms, rowid",
        SubagentColumns::LIST
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let subagents =
        statement.query_map(params![chat_id.as_str(), after.map(|rev| rev.get().cast_signed())], subagent_from_row)?;
    Ok(subagents.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Notes how `event` changes the chat's subagents, in the transaction that records it, as `protocol`'s
/// `Subagent::note` says. Reads only the records `Subagent::touched_by` says the event can change, and writes back only
/// what the rule changed, so one left as it was keeps its revision, and what a newer build stored that this one can't
/// read is kept. Returns whether any changed.
pub(in super::super) fn note_subagents(tx: &Connection, event: &ChatEvent) -> Result<bool, StoreError> {
    let Some(touched) = Subagent::touched_by(event) else { return Ok(false) };
    let mut held = touched_records(tx, &event.chat_id, &touched)?;
    let read = held.clone();
    let mut changed = Subagent::note(&mut held, event);
    for now in &mut changed {
        if matches!(event.body, EventBody::SubagentEnded { .. })
            && let Some(report) = &now.report
        {
            now.report_repeats = repeated_by(report, tx, &now.chat_id, &now.id)?;
        }
        match read.iter().find(|was| was.id == now.id) {
            Some(was) => update(tx, was, now)?,
            None => insert(tx, now)?,
        }
    }
    Ok(!changed.is_empty())
}

fn touched_records(tx: &Connection, chat: &ChatId, touched: &TouchedSubagents) -> Result<Vec<Subagent>, StoreError> {
    let read = |which: &str, values: &[&dyn ToSql]| -> rusqlite::Result<Vec<Subagent>> {
        tx.prepare_cached(&format!(
            "SELECT {} FROM subagents WHERE session_id = ?1 AND {which}",
            SubagentColumns::LIST
        ))?
        .query_map(values, subagent_from_row)?
        .collect()
    };
    let chat = chat.as_str();
    Ok(match touched {
        TouchedSubagents::One(id) => read("id = ?2", params![chat, id.as_str()])?,
        TouchedSubagents::Starting { subagent, call } => {
            read("(id = ?2 OR call = ?3)", params![chat, subagent.as_str(), call.as_str()])?
        }
        TouchedSubagents::Working => read("status = ?2", params![chat, text_of(&SubagentStatus::Working)])?,
    })
}

fn insert(tx: &Connection, subagent: &Subagent) -> Result<(), StoreError> {
    let sql = "INSERT INTO subagents
         (session_id, id, call, kind, description, prompt, in_background, status, started_at_ms, ended_at_ms, calls,
             report, model, context_tokens, lately, report_repeats)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
    tx.prepare_cached(sql)?.execute(params![
        subagent.chat_id.as_str(),
        subagent.id.as_str(),
        subagent.call.as_str(),
        subagent.kind,
        subagent.description,
        subagent.prompt,
        subagent.in_background,
        text_of(&subagent.status),
        subagent.started_at_ms,
        subagent.ended_at_ms,
        subagent.calls,
        subagent.report,
        subagent.model.as_ref().map(ModelName::as_str),
        subagent.context_tokens.map(u64::cast_signed),
        lately_column(subagent)?,
        serde_json::to_string(&subagent.report_repeats)?,
    ])?;
    Ok(())
}

// Each column the rule can change, set only when its flag says the rule changed it, so one this build read as
// something it doesn't know, or couldn't read, keeps what it holds. Which subagent it is, its call and what it was
// asked never change. The triggers set its revision.
const UPDATE: &str = "UPDATE subagents SET
         in_background = iif(?3, ?4, in_background),
         status = iif(?5, ?6, status),
         started_at_ms = iif(?7, ?8, started_at_ms),
         ended_at_ms = iif(?9, ?10, ended_at_ms),
         calls = iif(?11, ?12, calls),
         report = iif(?13, ?14, report),
         model = iif(?15, ?16, model),
         context_tokens = iif(?17, ?18, context_tokens),
         lately = iif(?19, ?20, lately),
         report_repeats = iif(?21, ?22, report_repeats)
     WHERE session_id = ?1 AND id = ?2";

fn update(tx: &Connection, was: &Subagent, now: &Subagent) -> Result<(), StoreError> {
    tx.prepare_cached(UPDATE)?.execute(params![
        now.chat_id.as_str(),
        now.id.as_str(),
        was.in_background != now.in_background,
        now.in_background,
        was.status != now.status,
        text_of(&now.status),
        was.started_at_ms != now.started_at_ms,
        now.started_at_ms,
        was.ended_at_ms != now.ended_at_ms,
        now.ended_at_ms,
        was.calls != now.calls,
        now.calls,
        was.report != now.report,
        now.report,
        was.model != now.model,
        now.model.as_ref().map(ModelName::as_str),
        was.context_tokens != now.context_tokens,
        now.context_tokens.map(u64::cast_signed),
        was.lately != now.lately,
        lately_column(now)?,
        was.report_repeats != now.report_repeats,
        serde_json::to_string(&now.report_repeats)?,
    ])?;
    Ok(())
}

fn lately_column(subagent: &Subagent) -> Result<Option<String>, StoreError> {
    Ok(subagent.lately.as_ref().map(serde_json::to_string).transpose()?)
}

fn subagent_from_row(row: &Row<'_>) -> rusqlite::Result<Subagent> {
    let c = SubagentColumns::at(0);
    Ok(Subagent {
        chat_id: row.at::<String>(c.session_id)?.into(),
        id: row.at::<String>(c.id)?.into(),
        call: row.at::<String>(c.call)?.into(),
        kind: repaired_text_at(row, c.kind)?,
        description: repaired_text_at(row, c.description)?,
        prompt: repaired_text_at(row, c.prompt)?,
        in_background: row.at(c.in_background)?,
        // Written only by this hub, from a name that named a model. One that doesn't is none it knows of.
        model: row.at::<Option<String>>(c.model)?.and_then(|model| ModelName::try_from(model).ok()),
        status: text_at(row, c.status)?,
        started_at_ms: row.at(c.started_at_ms)?,
        ended_at_ms: row.at(c.ended_at_ms)?,
        context_tokens: row.at::<Option<i64>>(c.context_tokens)?.map(i64::cast_unsigned),
        calls: row.at(c.calls)?,
        report: repaired_text_at(row, c.report)?,
        rev: rev_of(row, c.rev)?,
        // Written only by this hub, as JSON. What it can't read is nothing it knows of.
        lately: json_at(row, c.lately)?,
        report_repeats: json_at(row, c.report_repeats)?.unwrap_or_default(),
    })
}

/// Half of a surrogate pair, which JavaScript writes, comes out of SQLite as three bytes that aren't UTF-8 in records
/// filled in from the CLI's own lines. The adapter makes each half U+FFFD, and so does this, so a record can't fail its
/// chat's list.
fn repaired_text_at(row: &Row<'_>, column: Column) -> rusqlite::Result<Option<String>> {
    let ValueRef::Text(mut bytes) = row.borrowed_at(column)? else { return row.at(column) };
    let mut text = String::with_capacity(bytes.len());
    loop {
        match std::str::from_utf8(bytes) {
            Ok(rest) => {
                text.push_str(rest);
                return Ok(Some(text));
            }
            Err(e) => {
                let (valid, rest) = bytes.split_at(e.valid_up_to());
                text.push_str(&String::from_utf8_lossy(valid));
                text.push(char::REPLACEMENT_CHARACTER);
                let half = matches!(rest, [0xed, 0xa0..=0xbf, 0x80..=0xbf, ..]);
                let skipped = if half { 3 } else { e.error_len().unwrap_or(rest.len()) };
                bytes = rest.get(skipped..).unwrap_or_default();
            }
        }
    }
}

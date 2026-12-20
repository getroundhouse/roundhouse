use std::sync::LazyLock;

use protocol::client::transcripts::{Outline, OutlineCursor, OutlineOutcome};
use protocol::model::{CompactionLine, PromptFrom, PromptLine, Seq, SessionId, SettledAt, Settlement, WorkspaceId};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use super::super::{ByColumn, Columns, OneValue, Scan, Store, StoreError, columns, lock, place_of, seq_column, seq_of};

columns! {
    struct PromptColumns {
        seq,
        text = "json_extract(body, '$.text')",
        files = "json_array_length(body, '$.attachments')",
        place,
        from = "json_extract(body, '$.from')",
    }
}

columns! {
    struct CompactionColumns {
        seq,
        place,
        by = "json_extract(body, '$.outcome.by')",
        before_tokens = "json_extract(body, '$.outcome.before_tokens')",
        after_tokens = "json_extract(body, '$.outcome.after_tokens')",
    }
}

columns! {
    struct SettlementColumns { prompt = "json_extract(body, '$.prompt')", seq, place, kind }
}

/// Oldest first.
pub(in crate::store) static PROMPTS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {} FROM events WHERE session_id = ?1 AND kind = 'user_prompt' \
         AND seq BETWEEN ?2 AND ?3 ORDER BY seq",
        PromptColumns::LIST
    )
});

/// In a chat's conversation, not its subagents', oldest first.
pub(in crate::store) static COMPACTIONS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT {} FROM events \
         WHERE session_id = ?1 AND kind = 'agent_compacted' AND subagent IS NULL AND seq BETWEEN ?2 AND ?3 \
         AND json_extract(body, '$.outcome.result') = 'compacted' ORDER BY seq",
        CompactionColumns::LIST
    )
});

/// Oldest first. One kind at a time, each read in order from the index of kinds and the two merged, where `kind IN`
/// would have SQLite read every event of the session in order.
pub(in crate::store) static SETTLEMENTS: LazyLock<String> = LazyLock::new(|| {
    let columns = SettlementColumns::LIST;
    format!(
        "SELECT {columns} FROM events \
         WHERE session_id = ?1 AND kind = 'prompt_taken' \
         AND seq BETWEEN ?2 AND ?3 AND json_extract(body, '$.prompt') IS NOT NULL \
         UNION ALL \
         SELECT {columns} FROM events \
         WHERE session_id = ?1 AND kind = 'prompt_dropped' \
         AND seq BETWEEN ?2 AND ?3 AND json_extract(body, '$.prompt') IS NOT NULL \
         ORDER BY seq"
    )
});

impl Store {
    /// A continuation stays on one connection. Appends above the first read's `last_seq`
    /// can't move a prompt on a later page, even if it was taken between reads.
    pub(crate) fn outline(
        &self,
        session: SessionId,
        cursor: Option<OutlineCursor>,
        scan: Scan,
        bytes: usize,
    ) -> Result<OutlineOutcome, StoreError> {
        let mut conn = self.reader_for(&scan).ok_or(StoreError::OutlineLimit)?;
        let tx = conn.transaction()?;
        let last = tx
            .query_row("SELECT last_seq FROM sessions WHERE id = ?", [session.as_str()], |row| seq_of(row, OneValue))
            .optional()?;
        let Some(last) = last else { return Ok(OutlineOutcome::TranscriptMissing) };
        let (from, through) = match cursor {
            None => (Seq::FIRST, last),
            Some(c) if c.from >= Seq::FIRST && c.from <= c.through && c.through <= last => (c.from, c.through),
            Some(_) => return Ok(OutlineOutcome::CursorExpired),
        };
        let mut read = Read { from, through, scan: Some(scan), bytes, next: None };
        let mut prompts = prompts(&tx, &session, &mut read)?;
        let compactions = compactions(&tx, &session, &mut read)?;
        if let Some(next) = read.next {
            prompts.truncate(prompts.partition_point(|line| line.seq() < next));
        }
        let page = Outline { session, through, prompts, compactions, next: read.next };
        if cursor.is_some() && !page.starts_at(from) {
            return Ok(OutlineOutcome::CursorExpired);
        }
        Ok(OutlineOutcome::Found(page))
    }

    /// Oldest first, with the last settlement for each prompt.
    /// Goes at client protocol 8. Clients on 6 ask for the two lists separately.
    pub fn prompt_lines(&self, session_id: &SessionId) -> Result<Vec<PromptLine>, StoreError> {
        prompts(&lock(&self.reader), session_id, &mut Read::all())
    }

    /// Successful compactions of the main conversation, oldest first, without summaries.
    /// Goes at client protocol 8. Clients on 6 ask for the two lists separately.
    pub fn compaction_lines(&self, session_id: &SessionId) -> Result<Vec<CompactionLine>, StoreError> {
        compactions(&lock(&self.reader), session_id, &mut Read::all())
    }

    /// Oldest first whichever chat it was in, without where it was settled. A line's `seq` is in its own chat's log, so
    /// two chats' lines can have the same one.
    pub fn workspace_prompt_lines(&self, workspace_id: &WorkspaceId) -> Result<Vec<PromptLine>, StoreError> {
        let conn = lock(&self.reader);
        // The columns aren't qualified, as no column of `sessions` has their names.
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM sessions s JOIN events e ON e.session_id = s.id AND e.kind = 'user_prompt' \
             WHERE s.workspace_id = ? ORDER BY e.ts_ms, s.created_at_ms, e.seq",
            PromptColumns::LIST
        ))?;
        lines_of(statement.query([workspace_id.as_str()])?, &mut Read::all())
    }
}

struct Read {
    from: Seq,
    through: Seq,
    scan: Option<Scan>,
    bytes: usize,
    next: Option<Seq>,
}

impl Read {
    // Client 6 and workspace history read the entire list.
    fn all() -> Self {
        Self { from: Seq::FIRST, through: Seq::new(u64::MAX), scan: None, bytes: usize::MAX, next: None }
    }

    fn check(&self) -> Result<(), StoreError> {
        if self.scan.as_ref().is_some_and(|scan| !scan.active()) {
            return Err(StoreError::OutlineLimit);
        }
        Ok(())
    }

    /// Reserve half the snapshot for each kind. Stop both before the first omitted line.
    /// Always try the first line so the cursor advances or the transport refuses the page.
    fn fits(&mut self, seq: Seq, used: usize, first: bool) -> Result<bool, StoreError> {
        self.check()?;
        if self.next.is_some_and(|end| seq >= end) {
            return Ok(false);
        }
        if !first && used > self.bytes / 2 {
            self.next = Some(seq);
            return Ok(false);
        }
        Ok(true)
    }
}

fn prompts(conn: &Connection, session_id: &SessionId, read: &mut Read) -> Result<Vec<PromptLine>, StoreError> {
    let mut statement = conn.prepare_cached(&PROMPTS)?;
    let mut lines = lines_of(
        statement.query(params![session_id.as_str(), seq_column(read.from), seq_column(read.through)])?,
        read,
    )?;
    if !lines.is_empty() {
        settle(conn, session_id, read, &mut lines)?;
    }
    Ok(lines)
}

fn compactions(conn: &Connection, session_id: &SessionId, read: &mut Read) -> Result<Vec<CompactionLine>, StoreError> {
    let c = CompactionColumns::at(0);
    let mut statement = conn.prepare_cached(&COMPACTIONS)?;
    let mut rows = statement.query(params![session_id.as_str(), seq_column(read.from), seq_column(read.through)])?;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let seq = seq_of(row, c.seq)?;
        if !read.fits(seq, (lines.len() + 1) * size_of::<CompactionLine>(), lines.is_empty())? {
            break;
        }
        // Read as the event's body would be, so one who started it this build doesn't know is `Unknown`.
        let by = row.at::<Option<String>>(c.by)?.map_or(Value::Null, Value::String);
        let tokens = |column| row.at::<Option<i64>>(column).map(|tokens| tokens.and_then(|t| u64::try_from(t).ok()));
        lines.push(CompactionLine {
            seq,
            place: place_of(row, c.place)?,
            by: serde_json::from_value(by).unwrap_or_default(),
            before_tokens: tokens(c.before_tokens)?,
            after_tokens: tokens(c.after_tokens)?,
        });
    }
    Ok(lines)
}

/// The last event that took or dropped each prompt, by the prompt's `seq`, as [`SettledAt`] says.
fn settle(conn: &Connection, session_id: &SessionId, read: &Read, lines: &mut [PromptLine]) -> Result<(), StoreError> {
    let c = SettlementColumns::at(0);
    let mut statement = conn.prepare_cached(&SETTLEMENTS)?;
    let mut rows = statement.query(params![session_id.as_str(), seq_column(read.from), seq_column(read.through)])?;
    while let Some(row) = rows.next()? {
        read.check()?;
        let (prompt, seq, place) = (seq_of(row, c.prompt)?, seq_of(row, c.seq)?, place_of(row, c.place)?);
        let Ok(index) = lines.binary_search_by_key(&prompt, PromptLine::seq) else { continue };
        let how = if row.at::<String>(c.kind)? == "prompt_taken" { Settlement::Taken } else { Settlement::Dropped };
        // In order, so the last to name it stays.
        lines[index].settle(SettledAt { seq, place, how: Some(how) });
    }
    Ok(())
}

/// Who wrote it is the person where the prompt doesn't say.
fn lines_of(mut rows: rusqlite::Rows<'_>, read: &mut Read) -> Result<Vec<PromptLine>, StoreError> {
    let c = PromptColumns::at(0);
    let mut used = 0;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let seq = seq_of(row, c.seq)?;
        // Borrowed rather than copied, since a pasted log can be long and only its start is kept. A JSON string
        // comes out as text, and a missing one as null.
        let text = match row.borrowed_at(c.text)? {
            ValueRef::Text(text) => String::from_utf8_lossy(text),
            ValueRef::Null | ValueRef::Integer(_) | ValueRef::Real(_) | ValueRef::Blob(_) => "".into(),
        };
        let files = u32::try_from(row.at::<Option<i64>>(c.files)?.unwrap_or(0)).unwrap_or(u32::MAX);
        let place = place_of(row, c.place)?;
        // An object, which comes out as its JSON, and only where the person didn't write it.
        let line = PromptLine::new(seq, &text, files).placed(place);
        let from = row.at::<Option<String>>(c.from)?;
        used += size_of::<PromptLine>() + line.text().len() + from.as_ref().map_or(0, String::len);
        if !read.fits(seq, used, lines.is_empty())? {
            break;
        }
        let from = match from {
            Some(from) => serde_json::from_str(&from)?,
            None => PromptFrom::Person,
        };
        lines.push(line.written_by(from));
    }
    Ok(lines)
}

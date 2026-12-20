use std::collections::BTreeMap;
use std::ops::Range;

use protocol::find::Needle;
use protocol::model::{ProjectId, Seq, SessionId, WorkspaceId, WorkspaceStatus};
use protocol::worker::reads::{
    MOST_HITS, MessageKind, ProjectSummary, SearchPosition, SearchTranscript, TranscriptHit, TranscriptMatches,
};
use rusqlite::{Connection, params};

use super::index::terms;
use super::messages::{Message, MessageColumns};
use crate::store::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, seq_column, seq_of, text_at};

impl Store {
    pub(crate) fn search_transcript(
        &self,
        ask: &SearchTranscript,
        needle: &Needle,
    ) -> Result<TranscriptMatches, StoreError> {
        let search = Search { ask, needle };
        let terms = if ask.chat.is_none() { terms(needle.query()) } else { None };
        Ok(search.read(&mut lock(&self.finder).conn, terms.as_deref())?)
    }
}

struct Search<'a> {
    ask: &'a SearchTranscript,
    needle: &'a Needle,
}

type Hits = BTreeMap<SearchPosition, TranscriptHit>;

columns! { struct Scope { chat = "s.id", workspace = "w.id", status = "w.status" } }

/// A single chat or a query shorter than a trigram reads the two message kinds directly.
pub(super) fn scan_sql() -> String {
    format!(
        "SELECT {}, {} FROM workspaces w JOIN sessions s ON s.workspace_id=w.id
         CROSS JOIN events e INDEXED BY events_by_kind ON e.session_id=s.id
         WHERE (?1 IS NULL OR w.project_id=?1) AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR s.id=?3)
           AND e.kind IN ('user_prompt','turn_ended') AND e.subagent IS NULL",
        MessageColumns::LIST,
        Scope::LIST
    )
}

pub(super) fn candidates_sql() -> String {
    format!(
        "SELECT {}, {} FROM transcript_grams JOIN transcript_messages m ON m.id=transcript_grams.rowid
         JOIN sessions s ON s.id=m.chat JOIN workspaces w ON w.id=s.workspace_id
         JOIN events e ON e.session_id=m.chat AND e.seq=m.seq
         WHERE (?1 IS NULL OR w.project_id=?1) AND (?2 IS NULL OR w.id=?2) AND transcript_grams MATCH ?3",
        MessageColumns::LIST,
        Scope::LIST
    )
}

impl Search<'_> {
    fn read(&self, conn: &mut Connection, terms: Option<&str>) -> rusqlite::Result<TranscriptMatches> {
        let tx = conn.transaction()?;
        let mut hits = Hits::new();
        messages(
            &tx,
            self.ask.project_id.as_ref(),
            self.ask.workspace.as_ref(),
            self.ask.chat.as_ref(),
            terms,
            |_| Ok(true),
            |workspace, _, chat, message| self.consider(&tx, &workspace, &chat, &message, &mut hits),
        )?;
        let earlier = hits.len() > MOST_HITS;
        let mut hits: Vec<_> = hits.into_values().rev().take(MOST_HITS).collect();
        for hit in &mut hits {
            let (before, project) = context(&tx, &hit.position)?;
            hit.context_before = before;
            hit.project = Some(project);
        }
        Ok(TranscriptMatches { hits, earlier })
    }

    fn consider(
        &self,
        conn: &Connection,
        workspace: &WorkspaceId,
        chat: &SessionId,
        message: &Message,
        hits: &mut Hits,
    ) -> rusqlite::Result<()> {
        if self.ask.kind.is_some_and(|k| k != message.kind)
            || self.ask.from.is_some_and(|f| f != message.from)
            || self.ask.since_ms.is_some_and(|t| message.at_ms < t)
            || self.ask.until_ms.is_some_and(|t| message.at_ms >= t)
        {
            return Ok(());
        }
        let position = SearchPosition { chat: chat.clone(), at_ms: message.at_ms, seq: message.seq };
        if self.ask.before.as_ref().is_some_and(|p| &position >= p)
            || hits.len() > MOST_HITS && hits.first_key_value().is_some_and(|(p, _)| &position <= p)
        {
            return Ok(());
        }
        let Some(range) = self.needle.ranges(&message.text).next() else { return Ok(()) };
        // A prompt can be dropped after it has been indexed.
        if message.kind != MessageKind::Reply && dropped(conn, chat, message.seq, message.question.is_some())? {
            return Ok(());
        }
        hits.insert(
            position.clone(),
            TranscriptHit {
                project: None,
                position,
                workspace: workspace.clone(),
                from: message.from,
                kind: message.kind,
                snippet: snippet(&message.text, range),
                context_before: message.seq.next(),
            },
        );
        if hits.len() > MOST_HITS + 1 {
            hits.pop_first();
        }
        Ok(())
    }
}

pub(super) fn messages<E: From<rusqlite::Error>>(
    conn: &Connection,
    project: Option<&ProjectId>,
    workspace: Option<&WorkspaceId>,
    chat: Option<&SessionId>,
    terms: Option<&str>,
    accepts: impl Fn(WorkspaceStatus) -> Result<bool, E>,
    mut visit: impl FnMut(WorkspaceId, WorkspaceStatus, SessionId, Message) -> Result<(), E>,
) -> Result<(), E> {
    let scope = Scope::at(MessageColumns::COUNT);
    let sql = if terms.is_some() { candidates_sql() } else { scan_sql() };
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![
        project.map(ProjectId::as_str),
        workspace.map(WorkspaceId::as_str),
        terms.or_else(|| chat.map(SessionId::as_str))
    ])?;
    while let Some(row) = rows.next()? {
        let status = text_at(row, scope.status)?;
        if !accepts(status)? {
            continue;
        }
        if let Some(message) = Message::read(row)? {
            let chat = SessionId::from(row.at::<String>(scope.chat)?);
            let workspace = WorkspaceId::from(row.at::<String>(scope.workspace)?);
            visit(workspace, status, chat, message)?;
        }
    }
    Ok(())
}

/// Whether the chat no longer shows this prompt. `question` says it answered one, which only the current answer does.
pub(super) fn dropped(conn: &Connection, chat: &SessionId, seq: Seq, question: bool) -> rusqlite::Result<bool> {
    if question {
        // Only the current answer appears on the card, even if an older attempt was taken late.
        return conn
            .prepare_cached(
                "SELECT NOT EXISTS(SELECT 1 FROM chat_questions WHERE session_id=?1 AND replied=?2 AND NOT dropped)",
            )?
            .query_row(params![chat.as_str(), seq_column(seq)], OneValue::read);
    }
    conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM events WHERE session_id=?1 AND kind='prompt_dropped'
                       AND seq>?2 AND json_extract(body,'$.prompt')=?2)",
    )?
    .query_row(params![chat.as_str(), seq_column(seq)], OneValue::read)
}

fn context(conn: &Connection, p: &SearchPosition) -> rusqlite::Result<(Seq, ProjectSummary)> {
    columns! { struct Context {
        last = "coalesce((SELECT seq FROM events WHERE session_id=?1 AND kind='turn_ended'
            AND seq>=?2 AND subagent IS NULL AND NOT coalesce(json_extract(body,'$.only_compacted'),0)
            ORDER BY seq LIMIT 1),s.last_seq)",
        id = "p.id", name = "p.name"
    } }
    let c = Context::at(0);
    conn.prepare_cached(&format!(
        "SELECT {} FROM sessions s JOIN workspaces w ON s.workspace_id=w.id
         JOIN projects p ON w.project_id=p.id WHERE s.id=?1",
        Context::LIST
    ))?
    .query_row(params![p.chat.as_str(), seq_column(p.seq)], |row| {
        let project = ProjectSummary { id: row.at::<String>(c.id)?.into(), name: row.at(c.name)? };
        Ok((seq_of(row, c.last)?.next(), project))
    })
}

pub(super) fn snippet(text: &str, range: Range<usize>) -> String {
    let Range { start, end } = surrounding(text, range, 100);
    let left = if start > 0 { "…" } else { "" };
    let right = if end < text.len() { "…" } else { "" };
    format!("{left}{}{right}", &text[start..end])
}

pub(super) fn surrounding(text: &str, range: Range<usize>, chars: usize) -> Range<usize> {
    let start = text[..range.start].char_indices().rev().take(chars).last().map_or(range.start, |(i, _)| i);
    let end = text[range.end..].char_indices().nth(chars).map_or(text.len(), |(i, _)| range.end + i);
    start..end
}

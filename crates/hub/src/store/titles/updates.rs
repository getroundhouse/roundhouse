//! Read a bounded title request and check its inputs again in the transaction that applies the answer.
use std::collections::HashMap;

use protocol::event::titles::{ChatTitleCheck, Reason, TitleContext};
use protocol::model::{
    AccountId, AccountSource, AgentKind, ChatId, Seq, StartedBy, Title, TitleSource, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Serialize, Serializer};

use super::exchanges::{Exchange, exchanges};
use super::title_rows::Retitle;
use crate::store::chats::chat_on;
use crate::store::started_by::started_by_at;
use crate::store::workspaces::workspace_on;
use crate::store::{
    ByColumn as _, Chat, ChatLogin, Columns as _, OneValue, Store, StoreError, columns, lock, maybe_text_at,
    required_json_at, seq_column, seq_of, text_at, text_of,
};

pub(crate) fn check_workspace(workspace: &Workspace) -> Result<(), Reason> {
    automatic(workspace.title_source)?;
    if workspace.status == WorkspaceStatus::Ready { Ok(()) } else { Err(Reason::Unavailable) }
}

pub(super) fn automatic(source: TitleSource) -> Result<(), Reason> {
    match source {
        TitleSource::FirstLine | TitleSource::Generated => Ok(()),
        TitleSource::ByHand => Err(Reason::Manual),
        TitleSource::Unknown => Err(Reason::Unavailable),
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Previous {
    pub(super) title: Option<Title>,
    pub(super) source: TitleSource,
}

impl Serialize for Previous {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.generated().serialize(serializer)
    }
}

impl Previous {
    // A first line protects against a concurrent rename but isn't a title for the model to keep.
    pub(super) fn generated(&self) -> Option<&Title> {
        self.title.as_ref().filter(|_| self.source == TitleSource::Generated)
    }

    pub(super) fn replacement(&self) -> Retitle<'_> {
        Retitle::Regenerated { over: self.title.as_ref(), set: self.source }
    }
}

#[derive(Serialize)]
pub(crate) struct ChatInput {
    #[serde(rename = "current")]
    before: Previous,
    #[serde(skip)]
    pub prior_summary_seq: Option<Seq>,
    #[serde(flatten)]
    pub task: TitleContext,
    started_by: &'static str,
    turns: Vec<Exchange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_headline: Option<String>,
}

impl ChatInput {
    pub(crate) fn first(chat: &Chat, prompt: String) -> Self {
        Self {
            before: Previous { title: None, source: chat.title_source },
            prior_summary_seq: None,
            task: TitleContext::default(),
            started_by: starter(&chat.started_by),
            turns: Vec::new(),
            first_prompt: Some(prompt),
            issue_headline: None,
        }
    }

    pub(crate) fn record(&self, event: &mut ChatTitleCheck, model: &protocol::prompt::ModelSelection) {
        event.check.selection = Some(model.clone());
        event.previous_title.clone_from(&self.before.title);
        event.previous_source = self.before.source;
        event.input_turn_seqs = self.turns.iter().map(|e| e.end).collect();
        event.prior_summary_seq = self.prior_summary_seq;
        event.issue_headline_included = self.issue_headline.is_some();
    }
}

fn starter(by: &StartedBy) -> &'static str {
    match by {
        StartedBy::Person => "person",
        StartedBy::Chat { .. } => "chat",
        StartedBy::Unknown => "unknown",
    }
}

#[derive(Serialize, PartialEq, Eq)]
pub(crate) struct WorkspaceInput {
    #[serde(rename = "current")]
    pub(super) before: Previous,
    chats: Vec<Brief>,
}

#[derive(Serialize, PartialEq, Eq)]
struct Brief {
    label: String,
    title: Title,
    summary: Option<String>,
    started_by: String,
}

impl WorkspaceInput {
    pub(crate) fn counts(&self) -> (u64, u64) {
        (self.chats.len() as u64, self.chats.iter().filter(|c| c.summary.is_some()).count() as u64)
    }
}

fn enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT keep_titles_up_to_date FROM hub_settings", [], OneValue::read)
}

fn task(conn: &Connection, id: &ChatId) -> rusqlite::Result<(TitleContext, Option<Seq>)> {
    columns! { struct Saved { context, summary_seq } }
    let c = Saved::at(0);
    let sql = format!("SELECT {} FROM chat_title_context WHERE chat=?", Saved::LIST);
    conn.query_row(&sql, [id.as_str()], |row| {
        let seq = row.at::<Option<i64>>(c.summary_seq)?.map(|s| Seq::new(s.cast_unsigned()));
        Ok((required_json_at(row, c.context)?, seq))
    })
    .optional()
    .map(Option::unwrap_or_default)
}

pub(super) fn blocked(
    conn: &Connection,
    chat: &Chat,
    agent: AgentKind,
    end: Seq,
) -> Result<Option<Reason>, StoreError> {
    if !enabled(conn)? {
        return Ok(Some(Reason::Disabled));
    }
    if let Err(reason) = automatic(chat.title_source) {
        return Ok(Some(reason));
    }
    if !chat.is_open() || workspace_on(conn, &chat.workspace_id)?.status != WorkspaceStatus::Ready {
        return Ok(Some(Reason::Unavailable));
    }
    columns! { struct Current { agent, reply_seq } }
    let c = Current::at(0);
    let query =
        format!("SELECT {} FROM chats JOIN chat_execution ON chat_id = chats.id WHERE chats.id = ?", Current::LIST);
    let (current, reply) = conn.query_row(&query, [chat.id.as_str()], |row| {
        Ok((text_at::<AgentKind>(row, c.agent)?, seq_of(row, c.reply_seq)?))
    })?;
    if current != agent {
        return Ok(Some(Reason::AgentChanged));
    }
    if reply != end {
        return Ok(Some(Reason::NewTurn));
    }
    let newer: Option<String> = conn
        .query_row(
            "SELECT kind FROM events WHERE session_id=?1 AND seq>?2
            AND kind IN ('agent_changed','user_prompt','prompt_taken','turn_ended') ORDER BY seq DESC LIMIT 1",
            params![chat.id.as_str(), seq_column(end)],
            OneValue::read,
        )
        .optional()?;
    if let Some(kind) = newer {
        return Ok(Some(match kind.as_str() {
            "agent_changed" => Reason::AgentChanged,
            "turn_ended" => Reason::NewTurn,
            _ => Reason::NewPrompt,
        }));
    }
    let applied: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_title_context WHERE chat=?1 AND through>=?2)",
        params![chat.id.as_str(), seq_column(end)],
        OneValue::read,
    )?;
    Ok(applied.then_some(Reason::InputsChanged))
}

pub(crate) struct TitleAuthor {
    pub agent: AgentKind,
    pub source: TitleSource,
    pub login: Option<ChatLogin>,
}

impl Store {
    pub(crate) fn title_author(&self, id: &ChatId) -> Result<TitleAuthor, StoreError> {
        columns! { struct Author { agent, title_source, account_source, account_id } }
        let c = Author::at(0);
        let query =
            format!("SELECT {} FROM chats JOIN chat_execution ON chat_id = chats.id WHERE chats.id = ?", Author::LIST);
        Ok(lock(&self.reader).query_row(&query, [id.as_str()], |row| {
            let source = maybe_text_at(row, c.account_source)?;
            let account = row.at::<Option<String>>(c.account_id)?.map(AccountId::from);
            let login = (source != Some(AccountSource::Unknown)).then(|| ChatLogin::of(source, account.as_ref()));
            Ok(TitleAuthor { agent: text_at(row, c.agent)?, source: text_at(row, c.title_source)?, login })
        })?)
    }

    pub(crate) fn chat_title_input(
        &self,
        id: &ChatId,
        agent: AgentKind,
        end: Seq,
    ) -> Result<Result<ChatInput, Reason>, StoreError> {
        let conn = lock(&self.reader);
        let tx = conn.unchecked_transaction()?;
        let chat = chat_on(&tx, id)?;
        if let Some(reason) = blocked(&tx, &chat, agent, end)? {
            return Ok(Err(reason));
        }
        let turns = exchanges(&tx, id, end)?;
        if turns.is_empty() {
            return Ok(Err(Reason::NoExchange));
        }
        let (task, prior_summary_seq) = task(&tx, id)?;
        let input = ChatInput {
            before: Previous { title: chat.title, source: chat.title_source },
            task,
            prior_summary_seq,
            started_by: starter(&chat.started_by),
            turns,
            first_prompt: None,
            issue_headline: None,
        };
        Ok(Ok(input))
    }

    pub(crate) fn workspace_title_input(
        &self,
        id: &WorkspaceId,
        agent: AgentKind,
    ) -> Result<Option<WorkspaceInput>, StoreError> {
        let conn = lock(&self.reader);
        let tx = conn.unchecked_transaction()?;
        workspace_input(&tx, id, agent)
    }
}

pub(super) fn workspace_input(
    conn: &Connection,
    id: &WorkspaceId,
    agent: AgentKind,
) -> Result<Option<WorkspaceInput>, StoreError> {
    let workspace = workspace_on(conn, id)?;
    if !enabled(conn)? || check_workspace(&workspace).is_err() {
        return Ok(None);
    }
    // Keep a label for every starter, including manually named chats. Share a goal only if the
    // workspace agent wrote the latest summary and still handles that chat.
    columns! {
        struct Tab {
            id, started_by,
            title = "CASE WHEN title_source = 'generated' THEN title END",
            goal = "json_extract(t.context, '$.goal')",
        }
    }
    let c = Tab::at(0);
    let mut query = conn.prepare_cached(&format!(
        "SELECT {} FROM chats JOIN chat_execution e ON e.chat_id = chats.id
         LEFT JOIN chat_title_context t ON t.chat = chats.id AND t.agent = e.agent AND t.agent = ?2
         WHERE workspace_id = ?1 ORDER BY created_at_ms, id",
        Tab::LIST,
    ))?;
    let mut rows = query.query(params![id.as_str(), text_of(&agent)])?;
    let mut labels = HashMap::new();
    let mut tabs = Vec::new();
    while let Some(row) = rows.next()? {
        let label = format!("c{}", labels.len());
        labels.insert(ChatId::from(row.at::<String>(c.id)?), label.clone());
        if let Some(title) = row.at::<Option<String>>(c.title)? {
            tabs.push((label, Title::stored(title), row.at(c.goal)?, started_by_at(row, c.started_by)?));
        }
    }
    let mut chats = Vec::with_capacity(tabs.len());
    for (label, title, summary, starter) in tabs {
        let started_by = match starter {
            StartedBy::Chat { chat_id, .. } => labels.get(&chat_id).cloned().unwrap_or_else(|| "outside".into()),
            StartedBy::Person => "person".into(),
            StartedBy::Unknown => "unknown".into(),
        };
        chats.push(Brief { label, title, summary, started_by });
    }
    Ok((!chats.is_empty()).then_some(WorkspaceInput {
        before: Previous { title: workspace.title, source: workspace.title_source },
        chats,
    }))
}

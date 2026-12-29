//! Read a bounded title request and check its inputs again in the transaction that applies the answer.
use std::collections::HashMap;

use protocol::model::{
    AgentKind, Seq, Session, SessionId, StartedBy, Title, TitleSource, Workspace, WorkspaceId, WorkspaceStatus,
};
use protocol::short_text::start_of;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

use super::title_rows::{Retitle, TitleTarget, session};
use crate::store::sessions::session_on;
use crate::store::started_by::started_by_at;
use crate::store::workspaces::{workspace_from_row, workspace_on};
use crate::store::{
    ByColumn as _, Columns as _, OneValue, Store, StoreError, columns, lock, required_json_at, seq_column, text_of,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Task {
    pub goal: Option<String>,
    pub focus: Option<String>,
    pub responsibility: Option<String>,
    pub earlier_goals: Vec<String>,
}

pub(crate) fn can_update_workspace(workspace: &Workspace) -> bool {
    workspace.status == WorkspaceStatus::Ready && can_update(workspace.title_source)
}

pub(crate) fn can_update(source: TitleSource) -> bool {
    matches!(source, TitleSource::FirstLine | TitleSource::Generated)
}

#[derive(PartialEq, Eq)]
pub(crate) struct Previous {
    pub title: Option<Title>,
    source: TitleSource,
}

impl Previous {
    fn replacement(&self) -> Retitle<'_> {
        Retitle::Regenerated { over: self.title.as_ref(), set: self.source }
    }
}

#[derive(Serialize)]
pub(crate) struct ChatInput {
    #[serde(skip)]
    pub before: Previous,
    current: Option<Title>,
    #[serde(flatten)]
    pub task: Task,
    started_by: &'static str,
    turns: Vec<Exchange>,
}

#[derive(Serialize)]
struct Exchange {
    user: String,
    assistant: String,
}

#[derive(Serialize, PartialEq, Eq)]
pub(crate) struct WorkspaceInput {
    #[serde(skip)]
    pub before: Previous,
    current: Option<Title>,
    chats: Vec<Brief>,
}

#[derive(Serialize, PartialEq, Eq)]
struct Brief {
    label: String,
    title: Title,
    summary: Option<String>,
    started_by: String,
}

fn enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT keep_titles_up_to_date FROM hub_settings", [], OneValue::read)
}

fn task(conn: &Connection, id: &SessionId, agent: AgentKind) -> rusqlite::Result<Option<Task>> {
    conn.query_row(
        "SELECT context FROM chat_title_context WHERE chat=? AND agent=?",
        params![id.as_str(), text_of(&agent)],
        |row| required_json_at(row, OneValue),
    )
    .optional()
}

fn current(conn: &Connection, chat: &Session, end: Seq) -> Result<bool, StoreError> {
    if !enabled(conn)? || !can_update(chat.title_source) || !chat.is_open() {
        return Ok(false);
    }
    let newer: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM events WHERE session_id=?1 AND seq>?2
            AND kind IN ('agent_changed','user_prompt','prompt_taken','turn_ended'))
         OR EXISTS(SELECT 1 FROM chat_title_context WHERE chat=?1 AND through>=?2)",
        params![chat.id.as_str(), seq_column(end)],
        OneValue::read,
    )?;
    Ok(!newer && chat.reply_seq == end && workspace_on(conn, &chat.workspace_id)?.status == WorkspaceStatus::Ready)
}

impl Store {
    pub(crate) fn chat_title_input(
        &self,
        id: &SessionId,
        agent: AgentKind,
        end: Seq,
    ) -> Result<Option<ChatInput>, StoreError> {
        let conn = lock(&self.reader);
        let tx = conn.unchecked_transaction()?;
        let chat = session_on(&tx, id)?.session;
        if chat.agent != agent || !current(&tx, &chat, end)? {
            return Ok(None);
        }
        let turns = exchanges(&tx, id, end)?;
        if turns.is_empty() {
            return Ok(None);
        }
        let input = ChatInput {
            current: chat.title.clone().filter(|_| chat.title_source == TitleSource::Generated),
            before: Previous { title: chat.title, source: chat.title_source },
            task: task(&tx, id, agent)?.unwrap_or_default(),
            started_by: match chat.started_by {
                StartedBy::Person => "person",
                StartedBy::Session { .. } => "chat",
                StartedBy::Unknown => "unknown",
            },
            turns,
        };
        Ok(Some(input))
    }

    /// A keep decision still updates the responsibility. Neither write can outlive the turn it describes.
    pub(crate) fn apply_chat_title(
        &self,
        id: &SessionId,
        agent: AgentKind,
        end: Seq,
        before: &Previous,
        title: Option<&Title>,
        task: &Task,
    ) -> Result<Option<Session>, StoreError> {
        self.transaction(|tx| {
            let chat = session_on(tx, id)?.session;
            if chat.agent != agent
                || chat.title != before.title
                || chat.title_source != before.source
                || !current(tx, &chat, end)?
            {
                return Ok(None);
            }
            tx.execute(
                "INSERT INTO chat_title_context(chat, agent, through, context) VALUES(?,?,?,?)
                ON CONFLICT(chat,agent) DO UPDATE SET through=excluded.through, context=excluded.context",
                params![id.as_str(), text_of(&agent), seq_column(end), serde_json::to_string(task)?],
            )?;
            let Some(title) =
                title.filter(|t| Some(*t) != before.title.as_ref() || before.source != TitleSource::Generated)
            else {
                return Ok(None);
            };
            let how = before.replacement();
            let updated = TitleTarget::Chat(id.clone()).write(tx, title, how, session)?;
            Ok(updated.changed.then_some(updated.record))
        })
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

    pub(crate) fn apply_workspace_title(
        &self,
        id: &WorkspaceId,
        agent: AgentKind,
        input: &WorkspaceInput,
        title: &Title,
    ) -> Result<Option<Workspace>, StoreError> {
        self.transaction(|tx| {
            if workspace_input(tx, id, agent)?.as_ref() != Some(input) || input.current.as_ref() == Some(title) {
                return Ok(None);
            }
            let how = input.before.replacement();
            let edit = TitleTarget::Workspace(id.clone()).write(tx, title, how, workspace_from_row)?;
            Ok(edit.changed.then_some(edit.record))
        })
    }
}

fn workspace_input(
    conn: &Connection,
    id: &WorkspaceId,
    agent: AgentKind,
) -> Result<Option<WorkspaceInput>, StoreError> {
    let workspace = workspace_on(conn, id)?;
    if !enabled(conn)? || !can_update_workspace(&workspace) {
        return Ok(None);
    }
    // Keep a label for every starter, including manually named chats. Only generated titles and
    // the selected agent's current goals can leave the hub.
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
        labels.insert(SessionId::from(row.at::<String>(c.id)?), label.clone());
        if let Some(title) = row.at::<Option<String>>(c.title)? {
            tabs.push((label, Title::stored(title), row.at(c.goal)?, started_by_at(row, c.started_by)?));
        }
    }
    let mut chats = Vec::with_capacity(tabs.len());
    for (label, title, summary, starter) in tabs {
        let started_by = match starter {
            StartedBy::Session { session_id, .. } => {
                labels.get(&session_id).cloned().unwrap_or_else(|| "outside".into())
            }
            StartedBy::Person => "person".into(),
            StartedBy::Unknown => "unknown".into(),
        };
        chats.push(Brief { label, title, summary, started_by });
    }
    Ok((!chats.is_empty()).then_some(WorkspaceInput {
        current: workspace.title.clone().filter(|_| workspace.title_source == TitleSource::Generated),
        before: Previous { title: workspace.title, source: workspace.title_source },
        chats,
    }))
}

columns! {
    struct Line {
        kind = "e.kind",
        prompt = "CASE WHEN json_extract(p.body,'$.from.from') IS NULL OR json_extract(p.body,'$.from.from')='session'
                THEN substr(json_extract(p.body,'$.text'),1,1400) END",
        reply = "CASE WHEN json_extract(e.body,'$.outcome')='success'
              AND NOT coalesce(json_extract(e.body,'$.only_compacted'),0)
              AND NOT coalesce(json_extract(e.body,'$.request_failed'),0)
                THEN substr(json_extract(e.body,'$.result'),1,1400) END",
    }
}

/// Pair a prompt at delivery, even if it waited across a turn boundary. A steer joins that turn. A change of
/// agent ends the window, and only the final reply at a successful turn end can supply the agent's words.
fn exchanges(conn: &Connection, id: &SessionId, end: Seq) -> Result<Vec<Exchange>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {}
         FROM events e LEFT JOIN events p ON e.kind='prompt_taken' AND p.session_id=e.session_id
            AND p.seq=json_extract(e.body,'$.prompt') AND p.kind='user_prompt' AND p.subagent IS NULL
            AND NOT EXISTS (SELECT 1 FROM events d WHERE d.session_id=e.session_id AND d.kind='prompt_dropped'
                AND d.seq<=?2 AND json_extract(d.body,'$.prompt')=p.seq)
         WHERE e.session_id=?1 AND e.seq<=?2 AND e.subagent IS NULL
           AND e.kind IN ('agent_changed','turn_ended','prompt_taken')
         ORDER BY e.seq DESC LIMIT 96",
        Line::LIST,
    ))?;
    let c = Line::at(0);
    let mut rows = query.query(params![id.as_str(), seq_column(end)])?;
    let mut turns = Vec::new();
    let Some(last) = rows.next()? else { return Ok(turns) };
    let Some(answer) = last.at::<Option<String>>(c.reply)? else { return Ok(turns) };
    let mut reply = Some(answer);
    let mut requests = Vec::new();
    while let Some(row) = rows.next()? {
        let kind: String = row.at(c.kind)?;
        if kind == "prompt_taken" {
            if let Some(prompt) = row.at::<Option<String>>(c.prompt)? {
                requests.push(prompt);
            }
            continue;
        }
        if let Some(answer) = reply.take() {
            if !requests.is_empty() {
                turns.push(exchange(&mut requests, &answer, turns.is_empty()));
            } else if turns.is_empty() {
                return Ok(turns);
            }
        }
        if kind == "agent_changed" || turns.len() == 5 {
            break;
        }
        requests.clear();
        reply = row.at::<Option<String>>(c.reply)?;
    }
    if let Some(answer) = reply
        && !requests.is_empty()
        && turns.len() < 5
    {
        turns.push(exchange(&mut requests, &answer, turns.is_empty()));
    }
    turns.reverse();
    Ok(turns)
}

fn exchange(requests: &mut [String], answer: &str, newest: bool) -> Exchange {
    requests.reverse();
    let prompt = requests.join("\n");
    let budget: usize = if newest { 1400 } else { 650 };
    let user = start_of(&prompt, budget.saturating_sub(answer.chars().count().min(budget / 2))).0.to_owned();
    let assistant = start_of(answer, budget - user.chars().count()).0.to_owned();
    Exchange { user, assistant }
}

#[cfg(test)]
mod tests {
    use protocol::capability::conversation::HistoryFormat;
    use protocol::event::{EventBody, TurnOutcome};
    use protocol::fixtures::events::{replied, taken, text, user_prompt};
    use protocol::fixtures::turn_ended;
    use protocol::model::RunId;

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn only_known_automatic_titles_can_change() {
        assert!(can_update(TitleSource::FirstLine));
        assert!(can_update(TitleSource::Generated));
        assert!(!can_update(TitleSource::ByHand));
        assert!(!can_update(TitleSource::Unknown));
    }

    #[test]
    fn the_window_starts_at_the_agent_switch_and_pairs_at_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let id = SessionId::from("s");
        let add = |body| store.append(&id, Some(RunId::new(1)), &body).unwrap().event.seq;
        let first = add(user_prompt("Previous provider"));
        add(taken(first));
        add(replied("Previous answer", 1, 0.0));
        add(EventBody::AgentChanged {
            from: AgentKind::Claude,
            to: AgentKind::Codex,
            from_name: "First".into(),
            to_name: "Next".into(),
            history: HistoryFormat::Messages,
        });
        let prompt = add(user_prompt("Export"));
        add(taken(prompt));
        let queued = add(user_prompt("Import"));
        add(text("progress", "Only a progress message"));
        add(replied("Exported", 1, 0.0));
        add(taken(queued));
        let steer = add(user_prompt("Include quotes"));
        add(taken(steer));
        let end = add(replied("Imported", 1, 0.0));
        let read = |end| exchanges(&lock(&store.reader), &id, end).unwrap();
        let turns = read(end);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].user, "Export");
        assert_eq!(turns[0].assistant, "Exported");
        assert_eq!(turns[1].user, "Import\nInclude quotes");
        assert_eq!(turns[1].assistant, "Imported");
        let prompt = add(user_prompt("No answer"));
        add(taken(prompt));
        assert!(read(add(turn_ended(TurnOutcome::Success))).is_empty());
    }

    #[test]
    fn excerpts_bound_unicode_text_and_give_the_newest_exchange_more_room() {
        let prompt = "新".repeat(1800);
        let answer = "答".repeat(1800);
        for (latest, limit) in [(true, 1400), (false, 650)] {
            let pair = exchange(&mut [prompt.clone()], &answer, latest);
            assert_eq!(pair.user.chars().count(), limit / 2);
            assert_eq!(pair.assistant.chars().count(), limit / 2);
        }
    }
}

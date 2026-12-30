use std::collections::BTreeMap;

use protocol::client::chat_lists::{ChatList, ChatRow, Expiration, Work, WorkspaceActivity, WorkspaceRow};
use protocol::client::chat_references::{ChatReference, Reference};
use protocol::event::TaskKind;
use protocol::model::{ChatId, Observed, SetupStatus, Title, WorkspaceId};
use protocol::prompt::says_or_carries;
use rusqlite::{Row, params_from_iter};

use super::super::questions::OPEN_QUESTIONS;
use super::super::scheduling::activity::{Activity, ActivityColumns, Phase, SOURCE};
use super::super::{ByColumn, Columns, Scan, Store, StoreError, columns, json_at, rev_of, seq_of, text_at};

columns! {
    struct WorkspaceColumns {
        id, project_id, repository_id, name, branch, status, provider, created_at_ms, archived_at_ms,
        user_active_at_ms, setup, rev, title, title_source, pull_request_link,
    }
}

columns! {
    struct Indicators {
        workspace = "c.workspace_id",
        follows = "EXISTS(SELECT 1 FROM follows WHERE session_id=c.id AND ended_at_ms IS NULL)"
    } then {
        id = "c.id", closed = "c.closed_at_ms", reply = "c.reply_seq", read = "c.read_seq",
        text = "json_extract(c.draft, '$.text')", files = "coalesce(json_array_length(c.draft,'$.files'),0)",
        open_questions = "(SELECT count(*) FROM open_questions WHERE session_id=c.id)"
    }
}

columns! {
    struct Label { title = "c.title", source = "c.title_source", created = "c.created_at_ms", sent = "c.user_active_at_ms" }
}

struct IndicatorsForChat {
    work: Work,
    phase: Phase,
    open_questions: u32,
    drafted: bool,
    follows: bool,
    expiration: Option<Expiration>,
}

fn work(activity: &Activity, follows: bool) -> Work {
    if activity.stopped_short() {
        return Work::Failed;
    }
    match activity.phase {
        Phase::Running => Work::Working,
        Phase::Background
            if activity.execution.as_ref().is_some_and(|e| e.tasks.iter().any(|t| t.kind == TaskKind::Subagent)) =>
        {
            Work::Working
        }
        Phase::Background => Work::Background,
        Phase::Idle if follows => Work::Background,
        Phase::Idle | Phase::WaitingApproval | Phase::Interrupted => Work::Idle,
    }
}

impl IndicatorsForChat {
    fn read(row: &Row<'_>, activity: &Activity, expiry: impl FnOnce() -> Option<Expiration>) -> rusqlite::Result<Self> {
        let c = Indicators::at(0);
        let phase = activity.phase;
        let follows = row.at(c.follows)?;
        let work = work(activity, follows);
        let open_questions = row.at(c.open_questions)?;
        let text = row.at::<Option<String>>(c.text)?;
        let drafted = says_or_carries(text.as_deref().unwrap_or_default(), row.at(c.files)?);
        let expiration = if phase == Phase::Running { None } else { expiry() };
        Ok(Self { work, phase, open_questions, drafted, follows, expiration })
    }

    fn include(self, summary: &mut WorkspaceActivity) {
        summary.waiting_for_approval += u32::from(self.phase == Phase::WaitingApproval);
        summary.open_questions += self.open_questions;
        summary.drafted |= self.drafted;
        summary.expirations.extend(self.expiration);
        match self.work {
            Work::Working => summary.working += 1,
            Work::Failed => summary.stopped_short += 1,
            Work::Background => summary.background += 1,
            Work::Idle | Work::Unknown => {}
        }
    }
}

fn workspaces(
    tx: &rusqlite::Transaction<'_>,
    scan: &Scan,
    only: Option<&str>,
) -> Result<BTreeMap<WorkspaceId, WorkspaceRow>, StoreError> {
    let filter = if only.is_some() { "WHERE id IN (SELECT value FROM json_each(?))" } else { "" };
    let sql = format!("SELECT {} FROM workspaces {filter}", WorkspaceColumns::LIST);
    let mut workspaces = tx.prepare_cached(&sql)?;
    let mut result = BTreeMap::new();
    let mut rows = workspaces.query(params_from_iter(only))?;
    let w = WorkspaceColumns::at(0);
    while let Some(row) = rows.next()? {
        scan.check()?;
        let id = WorkspaceId::from(row.at::<String>(w.id)?);
        result.insert(
            id.clone(),
            WorkspaceRow {
                id,
                project_id: row.at::<String>(w.project_id)?.into(),
                repository_id: row.at::<Option<String>>(w.repository_id)?.map(Into::into),
                name: row.at(w.name)?,
                branch: row.at::<String>(w.branch)?.into(),
                status: text_at(row, w.status)?,
                provider: row.at::<String>(w.provider)?.into(),
                created_at_ms: row.at(w.created_at_ms)?,
                archived_at_ms: row.at(w.archived_at_ms)?,
                user_active_at_ms: row.at(w.user_active_at_ms)?,
                setup: json_at(row, w.setup)?.unwrap_or(SetupStatus::Unknown),
                rev: rev_of(row, w.rev)?,
                title: row.at::<Option<String>>(w.title)?.map(Title::stored),
                title_source: text_at(row, w.title_source)?,
                pull_request_link: json_at(row, w.pull_request_link)?,
                activity: WorkspaceActivity::default(),
                lines: Observed::NotKnown,
                pull_request: None,
            },
        );
    }
    Ok(result)
}

impl Store {
    /// Both scans use one read transaction. The initial scan folds each chat into its workspace and drops it.
    pub(super) fn workspace_rows(
        &self,
        scan: &Scan,
        only: Option<&super::index::Stored>,
        expiry: impl Fn(&WorkspaceId, &ChatId) -> Option<Expiration>,
    ) -> Result<BTreeMap<WorkspaceId, WorkspaceRow>, StoreError> {
        // A first index can visit every chat. A direct link must be able to open during that scan.
        let mut bulk;
        let mut scoped;
        let tx = if only.is_none() {
            bulk = self.database.read_only()?;
            bulk.transaction()?
        } else {
            scoped = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
            scoped.transaction()?
        };
        let ids = only.map(|changed| serde_json::to_string(&changed.workspaces)).transpose()?;
        let mut result = workspaces(&tx, scan, ids.as_deref())?;
        if only.is_some_and(|changed| changed.activity.is_empty()) {
            return Ok(result);
        }
        let chats = match only {
            Some(changed) if changed.activity.len() < changed.workspaces.len() => {
                Some(serde_json::to_string(&changed.activity)?)
            }
            _ => ids,
        };
        let only = chats.as_deref();
        let filter = if only.is_some() { "WHERE c.workspace_id IN (SELECT value FROM json_each(?))" } else { "" };
        let sql = format!("{OPEN_QUESTIONS} SELECT {}, {} {SOURCE} {filter}", Indicators::LIST, ActivityColumns::LIST);
        let mut statement = tx.prepare_cached(&sql)?;
        let mut rows = statement.query(params_from_iter(only))?;
        let c = Indicators::at(0);
        while let Some(row) = rows.next()? {
            scan.check()?;
            let workspace = WorkspaceId::from(row.at::<String>(c.workspace)?);
            let Some(entry) = result.get_mut(&workspace) else { continue };
            let activity = Activity::from_row(row, Indicators::COUNT)?;
            entry.activity.has_chats = true;
            let running = match activity.phase {
                Phase::Running | Phase::WaitingApproval => true,
                Phase::Background => {
                    activity.execution.as_ref().is_some_and(|e| e.tasks.iter().any(|task| task.kind != TaskKind::Wait))
                }
                Phase::Idle | Phase::Interrupted => false,
            };
            entry.activity.running += u32::from(running);
            if row.at::<Option<i64>>(c.closed)?.is_some() {
                continue;
            }
            entry.activity.unread += u32::from(seq_of(row, c.reply)? > seq_of(row, c.read)?);
            let id = ChatId::from(row.at::<String>(c.id)?);
            IndicatorsForChat::read(row, &activity, || expiry(&workspace, &id))?.include(&mut entry.activity);
        }
        for row in result.values_mut() {
            row.activity.expirations.sort_by_key(|e| e.at_ms);
        }
        Ok(result)
    }

    pub(crate) fn chat_reference(&self, scan: &Scan, id: &ChatId) -> Result<Reference, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let sql =
            format!("SELECT {}, {}, {} {SOURCE} WHERE c.id=?", ActivityColumns::LIST, Label::LIST, Indicators::ROW);
        let mut statement = reader.prepare_cached(&sql)?;
        let mut rows = statement.query([id.as_str()])?;
        let Some(row) = rows.next()? else { return Ok(Reference::Missing(id.clone())) };
        let activity = Activity::from_row(row, 0)?;
        let label = Label::at(ActivityColumns::COUNT);
        let c = Indicators::at(ActivityColumns::COUNT + Label::COUNT);
        Ok(Reference::Found(ChatReference {
            id: id.clone(),
            workspace_id: row.at::<String>(c.workspace)?.into(),
            title: row.at::<Option<String>>(label.title)?.map(Title::stored),
            work: work(&activity, row.at(c.follows)?),
            agent: activity.agent,
        }))
    }

    pub(crate) fn chat_list(
        &self,
        scan: &Scan,
        workspace_id: WorkspaceId,
        expiry: impl Fn(&ChatId) -> Option<Expiration>,
    ) -> Result<ChatList, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let sql = format!(
            "{OPEN_QUESTIONS} SELECT {}, {}, {} {SOURCE} WHERE c.workspace_id=? ORDER BY c.created_at_ms, c.id",
            Indicators::LIST,
            ActivityColumns::LIST,
            Label::LIST
        );
        let mut statement = reader.prepare_cached(&sql)?;
        let mut rows = statement.query([workspace_id.as_str()])?;
        let (c, l) = (Indicators::at(0), Label::at(Indicators::COUNT + ActivityColumns::COUNT));
        let mut chats = Vec::new();
        while let Some(row) = rows.next()? {
            scan.check()?;
            let id = ChatId::from(row.at::<String>(c.id)?);
            let activity = Activity::from_row(row, Indicators::COUNT)?;
            let facts = IndicatorsForChat::read(row, &activity, || expiry(&id))?;
            let created_at_ms = row.at::<i64>(l.created)?;
            let sent = row.at::<Option<i64>>(l.sent)?.or(activity.started);
            let closed_at_ms = row.at(c.closed)?;
            chats.push(ChatRow {
                id,
                title: row.at::<Option<String>>(l.title)?.map(Title::stored),
                title_source: text_at(row, l.source)?,
                created_at_ms,
                closed_at_ms,
                last_active_at_ms: sent.map_or(created_at_ms, |t| t.max(created_at_ms)),
                reply_seq: seq_of(row, c.reply)?,
                read_seq: seq_of(row, c.read)?,
                agent: activity.agent,
                work: facts.work,
                waiting: facts.phase == Phase::WaitingApproval,
                open_questions: facts.open_questions,
                drafted: facts.drafted,
                expiration: closed_at_ms.is_none().then_some(facts.expiration).flatten(),
                run: activity.execution.and_then(|e| e.run.map(|run| run.id)),
                active: facts.follows
                    || matches!(facts.phase, Phase::Running | Phase::Background | Phase::WaitingApproval),
            });
        }
        Ok(ChatList { workspace_id, chats })
    }
}

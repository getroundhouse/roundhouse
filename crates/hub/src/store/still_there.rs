//! Asked as a change to what goes with a record takes its revision, so what the hub keeps in memory of a record that's
//! gone is never kept.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use protocol::model::{
    AccountId, ChatId, ChildWorktreeId, FollowId, GithubAccountId, GithubAppId, RepositoryId, Rev, RunId, WorkspaceId,
    WorkspaceStatus,
};
use rusqlite::{Connection, OptionalExtension, Params, params};

use super::database::{bump, lock};
use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, text_of};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Record {
    Workspace(WorkspaceId),
    /// There while the workspace is, unless it's archived.
    Worktree(WorkspaceId),
    /// Its record stays once it's removed, until its workspace goes.
    ChildWorktree(ChildWorktreeId),
    Chat(ChatId),
    /// There until it ends.
    Follow(FollowId),
    Account(AccountId),
    Repository(RepositoryId),
    GithubAccount(GithubAccountId),
    App(GithubAppId),
}

impl Store {
    /// Asked under the same hold of the writer, so no write removes or archives it in between. `None`, with no revision
    /// taken, for a record that's gone, and for a workspace's worktree once the workspace is archived. With no record,
    /// it's only the revision.
    pub(crate) fn next_rev_while_there(&self, record: Option<&Record>) -> Result<Option<Rev>, StoreError> {
        let conn = lock(&self.writer);
        if let Some(record) = record
            && !there(&conn, record)?
        {
            return Ok(None);
        }
        Ok(Some(Rev::new(bump(&conn, "rev")?)))
    }
}

/// The records the hub has as it starts, which it reads to forget what goes with one that's gone.
pub(crate) struct RecordsThere {
    workspaces: HashSet<WorkspaceId>,
    /// The workspaces that aren't archived.
    worktrees: HashSet<WorkspaceId>,
    child_worktrees: HashSet<ChildWorktreeId>,
    chats: HashSet<ChatId>,
    pub(crate) runs: HashMap<ChatId, RunId>,
    /// Those that haven't ended.
    follows: HashSet<FollowId>,
    accounts: HashSet<AccountId>,
    repositories: HashSet<RepositoryId>,
    github_accounts: HashSet<GithubAccountId>,
    apps: HashSet<GithubAppId>,
}

impl RecordsThere {
    pub(crate) fn has(&self, record: &Record) -> bool {
        match record {
            Record::Workspace(id) => self.workspaces.contains(id),
            Record::Worktree(id) => self.worktrees.contains(id),
            Record::ChildWorktree(id) => self.child_worktrees.contains(id),
            Record::Chat(id) => self.chats.contains(id),
            Record::Follow(id) => self.follows.contains(id),
            Record::Account(id) => self.accounts.contains(id),
            Record::Repository(id) => self.repositories.contains(id),
            Record::GithubAccount(id) => self.github_accounts.contains(id),
            Record::App(id) => self.apps.contains(id),
        }
    }
}

impl Store {
    pub(crate) fn records_there(&self) -> Result<RecordsThere, StoreError> {
        let conn = lock(&self.reader);
        let archived = text_of(&WorkspaceStatus::Archived);
        columns! { struct Run { session_id, id = "json_extract(execution, '$.run.id')" } }
        let c = Run::at(0);
        let runs =
            format!("SELECT {} FROM scheduled_sessions WHERE json_extract(execution, '$.run') IS NOT NULL", Run::LIST);
        Ok(RecordsThere {
            workspaces: ids(&conn, "SELECT id FROM workspaces", [])?,
            worktrees: ids(&conn, "SELECT id FROM workspaces WHERE status != ?", [archived])?,
            child_worktrees: ids(&conn, "SELECT id FROM child_worktrees", [])?,
            chats: ids(&conn, "SELECT id FROM chats", [])?,
            runs: conn
                .prepare(&runs)?
                .query_map([], |row| Ok((ChatId::from(row.at::<String>(c.session_id)?), RunId::new(row.at(c.id)?))))?
                .collect::<rusqlite::Result<_>>()?,
            follows: ids(&conn, "SELECT id FROM follows WHERE ended_at_ms IS NULL", [])?,
            accounts: ids(&conn, "SELECT id FROM accounts", [])?,
            repositories: ids(&conn, "SELECT id FROM repositories", [])?,
            github_accounts: ids(&conn, "SELECT id FROM github_accounts", [])?,
            apps: conn
                .prepare("SELECT id FROM github_apps")?
                .query_map([], OneValue::read::<u64>)?
                .map(|id| id.map(GithubAppId::new))
                .collect::<rusqlite::Result<_>>()?,
        })
    }
}

fn ids<T: From<String> + Eq + Hash>(
    conn: &Connection,
    query: &str,
    params: impl Params,
) -> rusqlite::Result<HashSet<T>> {
    conn.prepare(query)?.query_map(params, OneValue::read::<String>)?.map(|id| id.map(T::from)).collect()
}

pub(super) fn require_chat(conn: &Connection, id: &ChatId) -> Result<(), StoreError> {
    if chat_exists(conn, id)? { Ok(()) } else { Err(StoreError::NotFound { kind: "chat", id: id.to_string() }) }
}

fn chat_exists(conn: &Connection, id: &ChatId) -> rusqlite::Result<bool> {
    found(conn, "SELECT 1 FROM chats WHERE id = ?", [id.as_str()])
}

fn there(conn: &Connection, record: &Record) -> rusqlite::Result<bool> {
    match record {
        Record::Workspace(id) => found(conn, "SELECT 1 FROM workspaces WHERE id = ?", [id.as_str()]),
        Record::Worktree(id) => {
            let archived = text_of(&WorkspaceStatus::Archived);
            found(conn, "SELECT 1 FROM workspaces WHERE id = ? AND status != ?", params![id.as_str(), archived])
        }
        Record::ChildWorktree(id) => found(conn, "SELECT 1 FROM child_worktrees WHERE id = ?", [id.as_str()]),
        Record::Chat(id) => chat_exists(conn, id),
        Record::Follow(id) => found(conn, "SELECT 1 FROM follows WHERE id = ? AND ended_at_ms IS NULL", [id.as_str()]),
        Record::Account(id) => found(conn, "SELECT 1 FROM accounts WHERE id = ?", [id.as_str()]),
        Record::Repository(id) => found(conn, "SELECT 1 FROM repositories WHERE id = ?", [id.as_str()]),
        Record::GithubAccount(id) => found(conn, "SELECT 1 FROM github_accounts WHERE id = ?", [id.as_str()]),
        Record::App(id) => found(conn, "SELECT 1 FROM github_apps WHERE id = ?", [id.get()]),
    }
}

fn found(conn: &Connection, query: &str, params: impl Params) -> rusqlite::Result<bool> {
    Ok(conn.prepare_cached(query)?.query_row(params, |_| Ok(())).optional()?.is_some())
}

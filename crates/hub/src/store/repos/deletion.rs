//! Check the archived state on the writer, then remove the records and search entries together.
use protocol::model::{
    ChatId, InstanceId, Project, ProjectId, ProviderName, RecordKey, RepoUrl, Rev, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use protocol::worker::RemoveProjectClones;
use rusqlite::{Connection, Transaction};

use super::archive::{checked, inactive};
use super::rows::project_repositories;
use crate::store::workspaces::workspace_on;
use crate::store::{OneValue, Store, StoreError, WorkspaceFact, current_rev, lock};

#[derive(Default)]
pub(crate) struct Deleted {
    pub records: Vec<RecordKey>,
    pub server_files: Vec<crate::login_files::LoginFile>,
    pub chats: Vec<(ChatId, WorkspaceId)>,
    callers: Vec<protocol::model::StartedBy>,
    pub workspaces: Vec<WorkspaceId>,
    pub instances: Vec<(ProviderName, InstanceId)>,
    pub clones: Option<RemoveProjectClones>,
}

impl Store {
    pub(crate) fn delete_project(&self, id: &ProjectId, expected: Rev) -> Result<(Project, Deleted, Rev), StoreError> {
        let deleted = self.deleting_events(|tx| {
            let project = checked(tx, id, expected, true)?;
            inactive(tx, id, None)?;
            if tx
                .prepare_cached("SELECT 1 FROM base_images WHERE project_id = ? AND built_at_ms IS NULL")?
                .exists([id.as_str()])?
            {
                return Err(StoreError::ArchiveBlocked("Wait for the machine image to finish building and try again."));
            }
            // A repository added again from a folder can still have an earlier managed clone.
            let mut gone = Deleted {
                clones: Some(RemoveProjectClones {
                    project_id: id.clone(),
                    legacy: legacy_clones(tx, id)?,
                    folders: ids(
                        tx,
                        "SELECT DISTINCT folder FROM local_clone_storage WHERE project_id = ? AND folder IS NOT NULL",
                        id.as_str(),
                    )?,
                }),
                ..Deleted::default()
            };
            for workspace in ids(tx, "SELECT id FROM workspaces WHERE project_id = ?", id.as_str())? {
                gone.remove_workspace(tx, &workspace.into())?;
            }
            for repo in project_repositories(tx, id)? {
                gone.records.push(RecordKey::Repository { id: repo.id });
            }
            for image in ids(tx, "SELECT instance_id FROM base_images WHERE project_id = ?", id.as_str())? {
                gone.retire(tx, &image)?;
            }
            for (id, file) in crate::store::tool_servers::remove_private_servers(tx, id)? {
                gone.records.push(RecordKey::ToolServer { id });
                gone.server_files.extend(file);
            }
            let secrets = "SELECT secret_file FROM oauth_clients WHERE project_id=? AND secret_file IS NOT NULL";
            gone.server_files.extend(
                ids(tx, secrets, id.as_str())?.iter().filter_map(|name| crate::login_files::LoginFile::parse(name)),
            );
            tx.execute("DELETE FROM projects WHERE id = ?", [id.as_str()])?;
            gone.records.push(RecordKey::Project { id: id.clone() });
            let rev = current_rev(tx)?;
            Ok((project, gone, rev))
        })?;
        self.project_changes.send_replace(());
        Ok(deleted)
    }

    pub(crate) fn delete_archive(
        &self,
        id: &WorkspaceId,
        expected: Rev,
    ) -> Result<(Workspace, Deleted, Rev), StoreError> {
        self.deleting_events(|tx| {
            let workspace = workspace_on(tx, id)?;
            if workspace.status != WorkspaceStatus::Archived || workspace.rev != expected {
                return Err(StoreError::ArchiveBlocked("Only an archived workspace can be deleted."));
            }
            let mut gone = Deleted::default();
            gone.remove_workspace(tx, id)?;
            let rev = current_rev(tx)?;
            Ok((workspace, gone, rev))
        })
    }
}

impl Store {
    /// A deleted event's row in the transcript index can go to the next message recorded, so what searches had read is
    /// forgotten once the deletion is written. A search that reads between the two can miss a message recorded there
    /// in a freed row, and shows nothing of the row's old one, whose chat is gone.
    fn deleting_events<T>(
        &self,
        delete: impl FnOnce(&Transaction<'_>) -> Result<(T, Deleted, Rev), StoreError>,
    ) -> Result<(T, Deleted, Rev), StoreError> {
        let mut writer = lock(&self.writer);
        let deleted = Self::transaction_on(&mut writer, delete);
        if let Ok((_, gone, _)) = &deleted {
            for (chat, workspace) in &gone.chats {
                self.chat_deleted(chat, workspace);
            }
            for caller in &gone.callers {
                self.starts_changed(caller);
            }
            for workspace in &gone.workspaces {
                self.workspace_changed(workspace, WorkspaceFact::Deleted);
            }
        }
        drop(writer);
        // Whether or not it says it deleted, since a commit that fails can still have been written.
        lock(&self.finder).forget();
        self.sidebar_changes.send_replace(());
        self.grant_changes.send_replace(());
        deleted
    }
}

/// Only older workspaces can use the hub machine's address-only clones. New workspaces never
/// acquire one, so the last project can retire it without blocking new projects during cleanup.
fn legacy_clones(conn: &Connection, id: &ProjectId) -> Result<Vec<RepoUrl>, StoreError> {
    let urls = ids(
        conn,
        "WITH old AS (
            SELECT project_id, json_extract(repo_source, '$.url') AS url FROM workspaces
            WHERE json_extract(NULLIF(repo_source, ''), '$.kind') = 'clone'
              AND json_extract(NULLIF(worker_environment, ''), '$.filesystem') = 'hub'
        )
        SELECT url FROM old WHERE project_id = ?1 EXCEPT SELECT url FROM old WHERE project_id != ?1",
        id.as_str(),
    )?;
    Ok(urls.into_iter().filter_map(|url| RepoUrl::try_from(url).ok()).collect())
}

fn ids(conn: &Connection, sql: &str, id: &str) -> Result<Vec<String>, StoreError> {
    Ok(conn.prepare_cached(sql)?.query_map([id], OneValue::read::<String>)?.collect::<rusqlite::Result<_>>()?)
}

impl Deleted {
    /// Retirement commits before the last reference goes away. A replacement hub finishes
    /// destroying an instance if this one stops between commit and the provider call.
    fn retire(&mut self, conn: &Connection, id: &str) -> Result<(), StoreError> {
        for provider in ids(conn, "SELECT provider FROM instances WHERE id = ?", id)? {
            conn.execute(
                "UPDATE instances SET stage = ? WHERE id = ?",
                rusqlite::params![crate::store::text_of(&crate::store::InstanceStage::Destroying), id],
            )?;
            self.instances.push((provider.into(), id.into()));
        }
        Ok(())
    }

    fn remove_workspace(&mut self, conn: &Connection, id: &WorkspaceId) -> Result<(), StoreError> {
        let key = id.as_str();
        let workspace = workspace_on(conn, id)?;
        self.callers.push(workspace.started_by);
        self.retire(conn, workspace.instance_id.as_str())?;
        for comment in ids(conn, "SELECT id FROM diff_comments WHERE workspace_id = ?", key)? {
            self.records.push(RecordKey::Comment { id: comment.into() });
        }
        conn.execute("DELETE FROM diff_comments WHERE workspace_id = ?", [key])?;
        conn.execute("DELETE FROM child_worktrees WHERE workspace_id = ?", [key])?;
        let starts = "SELECT DISTINCT started_by FROM chats WHERE workspace_id = ? AND started_by IS NOT NULL";
        let mut statement = conn.prepare_cached(starts)?;
        for start in statement.query_map([key], |row| crate::store::started_by::started_by_at(row, OneValue))? {
            self.callers.push(start?);
        }
        for chat in ids(conn, "SELECT id FROM chats WHERE workspace_id = ?", key)? {
            self.remove_chat(conn, chat.into(), id)?;
        }
        conn.execute("DELETE FROM workspaces WHERE id = ?", [key])?;
        self.records.push(RecordKey::Workspace { id: id.clone() });
        self.workspaces.push(id.clone());
        Ok(())
    }

    fn remove_chat(&mut self, conn: &Connection, id: ChatId, workspace: &WorkspaceId) -> Result<(), StoreError> {
        let key = id.as_str();
        for proposal in ids(conn, "SELECT id FROM proposals WHERE session_id = ?", key)? {
            self.records.push(RecordKey::Proposal { id: proposal.into() });
        }
        for subagent in ids(conn, "SELECT call FROM subagents WHERE session_id = ?", key)? {
            self.records.push(RecordKey::Subagent { chat_id: id.clone(), subagent: subagent.into() });
        }
        for message in ids(conn, "SELECT message FROM replies_heard WHERE session_id = ?", key)? {
            self.records.push(RecordKey::ReplyHeard { chat_id: id.clone(), message: message.into() });
        }
        for question in ids(conn, "SELECT question_id FROM chat_questions WHERE session_id = ?", key)? {
            self.records.push(RecordKey::OpenQuestion { chat_id: id.clone(), question_id: question.into() });
        }
        conn.execute("DELETE FROM attachments WHERE session_id = ?", [key])?;
        conn.execute("DELETE FROM events WHERE session_id = ?", [key])?;
        conn.execute("DELETE FROM subagents WHERE session_id = ?", [key])?;
        conn.execute("DELETE FROM chats WHERE id = ?", [key])?;
        self.chats.push((id, workspace.clone()));
        Ok(())
    }
}

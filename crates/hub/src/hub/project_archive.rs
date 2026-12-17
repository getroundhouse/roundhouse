use std::sync::Arc;

use protocol::client::records::{ArchiveChange, ChangeArchive, ChangeProject, ProjectChange};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Project, RecordKey, Rev, Workspace};

use super::{Hub, RepositoryReach, RepositoryUnlinked};
use crate::store::Deleted;

impl Hub {
    pub(crate) async fn change_project(self: &Arc<Self>, asked: ChangeProject) -> Result<Project, ApiError> {
        let ChangeProject { id, expected, change } = asked;
        if matches!(change, ProjectChange::Delete) {
            let servers = Arc::clone(&self.tool_servers);
            let (last, gone, rev) = super::off_thread(move || servers.delete_project(&id, expected)).await?;
            self.after_delete(gone, rev).await;
            return Ok(last);
        }
        let archive = if let ProjectChange::Archive { force } = change {
            let project = id.clone();
            let current = self.blocking(move |store| store.get_project(&project)).await?;
            if current.archived_at_ms.is_some() || current.rev != expected {
                return Err(ApiError::new(ErrorCode::Conflict, "The project changed. Check it and try again."));
            }
            self.archive_affected(&id, None, force).await?;
            true
        } else {
            false
        };
        let changed = self.blocking(move |store| store.set_archived(&id, expected, archive)).await?;
        self.notify(HubNotice::Project(changed.clone()));
        Ok(changed)
    }

    pub(crate) async fn change_archive(self: &Arc<Self>, asked: ChangeArchive) -> Result<Workspace, ApiError> {
        let ChangeArchive { id, expected, change } = asked;
        match change {
            ArchiveChange::Delete => {
                let (last, gone, rev) = self.blocking(move |store| store.delete_archive(&id, expected)).await?;
                self.after_delete(gone, rev).await;
                Ok(last)
            }
            ArchiveChange::Restore { project, repository } => {
                let workspace = id.clone();
                let (project, repos) = self
                    .blocking(move |store| store.restore_membership(&workspace, expected, project, repository.as_ref()))
                    .await?;
                for repo in repos {
                    self.notify(HubNotice::Repository(repo));
                }
                self.notify(HubNotice::Project(project));
                self.workspace_restore(id).await
            }
        }
    }

    async fn after_delete(self: &Arc<Self>, gone: Deleted, rev: Rev) {
        for record in gone.records {
            if let RecordKey::ToolServer { id } = record {
                self.announce_removed_server(id, rev);
                continue;
            }
            if let RecordKey::Repository { id } = &record {
                self.observation_gone::<RepositoryReach>(id.clone()).await;
                self.observation_gone::<RepositoryUnlinked>(id.clone()).await;
            }
            self.notify(HubNotice::Removed { record, rev });
        }
        for session_id in gone.sessions {
            let forgotten = self.sessions.lock().forget(&session_id);
            if let Some(session) = forgotten {
                session.end().await;
            }
            self.remove_session_files(&session_id).await;
        }
        for workspace in gone.workspaces {
            self.workspace_observations_gone(&workspace).await;
            self.remove_archived_git(&workspace).await;
        }
        for (name, id) in gone.instances {
            let result = match self.provider(&name) {
                Ok(provider) => self.finish_destroying_instance(provider.as_ref(), &id).await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                tracing::warn!(name: "archive.instance_left", error = error.message, "Couldn't retire an archived machine");
            }
        }
        if let Some(clones) = gone.clones
            && let Err(error) = self.with_project_worker(async move |worker| worker.call(clones).await).await
        {
            tracing::warn!(name: "project.clone_left", error = error.message, "Couldn’t remove the project's managed clones");
        }
    }
}

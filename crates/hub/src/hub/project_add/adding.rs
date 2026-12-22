use std::collections::hash_map::Entry;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::records::{
    AddTo, ProjectAdd, ProjectAddition, ProjectProgress, RepositoryChoice, RepositoryStep,
};
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ClientRequestId, ProjectId};
use tokio::sync::{OnceCell, watch};

use super::checking::{self, Checked};
use crate::hub::{Hub, new_id};
use crate::store::AddedProject;
use crate::store::operations::{Operation, Saved};
use crate::worker_link::WorkerLink;

pub(in crate::hub) struct Attempt {
    plan: ProjectAdd,
    progress: Mutex<ProjectAddition>,
    cancel: watch::Sender<bool>,
    outcome: OnceCell<Result<ProjectAddition, ApiError>>,
}

struct Running<'a> {
    hub: &'a Hub,
    id: &'a ClientRequestId,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.hub.additions.lock().remove(self.id);
    }
}

impl Attempt {
    fn new(plan: ProjectAdd) -> Self {
        let progress = ProjectAddition {
            steps: vec![RepositoryStep::Waiting; plan.repositories.len()],
            prepared: vec![],
            added: None,
        };
        Self { plan, progress: Mutex::new(progress), cancel: watch::channel(false).0, outcome: OnceCell::new() }
    }

    pub(super) fn step(&self, index: usize, step: RepositoryStep) {
        self.progress.lock().steps[index] = step;
    }

    pub(super) fn prepared(&self, index: usize, choice: RepositoryChoice) {
        let mut progress = self.progress.lock();
        if let Some((_, ready)) = progress.prepared.iter_mut().find(|(at, _)| *at == index) {
            *ready = choice;
        } else {
            progress.prepared.push((index, choice));
        }
    }

    pub(super) fn failed(&self, index: usize, error: ApiError) {
        self.step(index, RepositoryStep::Failed { message: error.message });
    }
}

pub(super) fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, message)
}

impl Hub {
    pub(crate) fn project_progress(&self, asked: &ProjectProgress) -> ProjectAddition {
        let Some(attempt) = self.additions.lock().get(&asked.client_request_id).cloned() else {
            return ProjectAddition::default();
        };
        if asked.cancel {
            attempt.cancel.send_replace(true);
        }
        attempt.progress.lock().clone()
    }

    pub(crate) async fn add_project(self: &Arc<Self>, plan: ProjectAdd) -> Result<ProjectAddition, ApiError> {
        if plan.repositories.is_empty() && !matches!(&plan.project, AddTo::Edit { remove, .. } if !remove.is_empty()) {
            return Err(invalid("Choose a repository."));
        }
        if let AddTo::New { name } = &plan.project {
            crate::store::checked_name(name).map_err(|_| invalid("Give the project a name."))?;
        }
        let attempt = match self.additions.lock().entry(plan.client_request_id.clone()) {
            Entry::Vacant(entry) => Arc::clone(entry.insert(Arc::new(Attempt::new(plan)))),
            Entry::Occupied(entry) if entry.get().plan == plan => Arc::clone(entry.get()),
            Entry::Occupied(_) => return Err(ApiError::new(ErrorCode::Conflict, "This ID is adding another project.")),
        };
        // The server's request task outlives its connection. A retry joins it through worker cleanup.
        attempt
            .outcome
            .get_or_init(|| async {
                let _running = Running { hub: self, id: &attempt.plan.client_request_id };
                let result = self.run_add(&attempt).await;
                self.keep_prepared(&attempt, result).await
            })
            .await
            .clone()
    }

    /// An add sent again after a timeout or disconnect mustn't report a repository we just made as a name
    /// collision. A deliberate retry uses the prepared choices and a fresh request ID. Plans with no creations
    /// can still retry in place.
    async fn keep_prepared(
        &self,
        attempt: &Attempt,
        result: Result<ProjectAddition, ApiError>,
    ) -> Result<ProjectAddition, ApiError> {
        let mut progress = attempt.progress.lock().clone();
        let Some(&(last, _)) = progress.prepared.last() else { return result };
        if let Err(error) = result {
            // Even the final project transaction can fail after the last creation.
            progress.steps[last] = RepositoryStep::Failed { message: error.message };
        }
        if let Some(operation) = Operation::current()
            && let Err(error) = operation.save_control(self, Saved::Prepared(progress.clone())).await
        {
            // If the store itself is unavailable, still give the caller the IDs it needs to continue.
            tracing::warn!(name: "project.receipt_failed", error = error.message, "Couldn't record the partial add");
        }
        Ok(progress)
    }

    async fn run_add(self: &Arc<Self>, attempt: &Attempt) -> Result<ProjectAddition, ApiError> {
        let plan = &attempt.plan;
        let request = plan.client_request_id.clone();
        if let Some(id) = self.blocking(move |store| store.project_added(&request)).await? {
            return Ok(ProjectAddition {
                steps: vec![RepositoryStep::Ready; plan.repositories.len()],
                prepared: vec![],
                added: Some(id),
            });
        }
        let id = match &plan.project {
            AddTo::New { .. } => ProjectId::from(new_id()),
            AddTo::Existing { id } | AddTo::Edit { id, .. } => {
                let project = id.clone();
                let project = self.blocking(move |store| store.get_project(&project)).await?;
                if project.archived_at_ms.is_some() {
                    return Err(invalid("Restore the project first."));
                }
                if let AddTo::Edit { expected, remove, force, .. } = &plan.project {
                    self.check_removal(&project, *expected, remove, &plan.repositories, *force).await?;
                }
                project.id
            }
        };
        let needs_git =
            plan.repositories.iter().any(|r| r.folder().is_some() || matches!(r, RepositoryChoice::NewLocal { .. }))
                || plan.clones.as_ref().is_some_and(|c| !c.managed);
        if needs_git {
            self.with_project_worker(async |link| self.carry_out_add(id, attempt, Some(&link)).await).await
        } else {
            self.carry_out_add(id, attempt, None).await
        }
    }

    async fn carry_out_add(
        self: &Arc<Self>,
        id: ProjectId,
        attempt: &Attempt,
        worker: Option<&WorkerLink>,
    ) -> Result<ProjectAddition, ApiError> {
        let plan = &attempt.plan;
        let mut cancelled = attempt.cancel.subscribe();
        let steps = self.prepare_repositories(plan, &id, attempt, worker);
        let checked = tokio::select! {
            biased;
            _ = cancelled.wait_for(|&cancel| cancel) => return Err(invalid("Adding the project was cancelled.")),
            result = steps => result?,
        };
        if checked.len() != plan.repositories.len() {
            return Ok(attempt.progress.lock().clone());
        }
        let _adding = self.links.adding.lock().await;
        if *cancelled.borrow() {
            return Err(invalid("Adding the project was cancelled."));
        }
        // Another client may have finished adding to the same project while we cloned.
        let held = self.all_project_repositories(&id).await?;
        for (index, row) in checked.iter().enumerate() {
            if held.iter().any(|r| r.id != row.repo.id && checking::same(r, &row.repo)) {
                attempt.failed(index, invalid(format!("{} is already in this project.", row.repo.name)));
                return Ok(attempt.progress.lock().clone());
            }
        }
        if let AddTo::Edit { remove, force, expected, .. } = &plan.project {
            let project = id.clone();
            if self.blocking(move |store| store.get_project(&project)).await?.rev != *expected {
                return Err(ApiError::new(ErrorCode::Conflict, "The project changed. Check it and try again."));
            }
            self.archive_affected(&id, Some(remove), *force).await?;
        }
        let unchanged = held.into_iter().filter(|r| !checked.iter().any(|c| c.repo.id == r.id)).collect::<Vec<_>>();
        let qualified = self.qualified_names(&unchanged, &checked);
        let mut repositories = Vec::new();
        for Checked { repo, found, .. } in checked {
            if let Some(found) = found {
                self.observation_read::<crate::hub::GithubRepository>(found.id, found.said, self.now_ms()).await;
            }
            repositories.push(repo);
        }
        let plan = plan.clone();
        let AddedProject { project, repositories, settings } =
            self.committing(move |store| store.finish_project(&plan, &id, &repositories, &qualified)).await?;
        for repo in repositories {
            self.notify(HubNotice::Repository(repo));
        }
        self.notify(HubNotice::HubSettings(settings));
        {
            let mut progress = attempt.progress.lock();
            progress.prepared.clear();
            progress.added = Some(project.id.clone());
        }
        self.notify(HubNotice::Project(project));
        self.links.wanted.notify_one();
        Ok(attempt.progress.lock().clone())
    }
}

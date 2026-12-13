use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use github::{RepositoryAsk, RepositoryFound};
use protocol::client::ApiError;
use protocol::client::records::{ProjectAdd, ProjectFolder, RepositoryChoice, RepositoryStep};
use protocol::model::{AddressForm, Linking, ProjectId, RepoLink, RepoOrigin, Repository, Rev};
use protocol::worker::{CloneRepository, ReadRepoUrl};

use super::adding::{Attempt, invalid};
use crate::hub::repos::find_repo_root;
use crate::hub::{Hub, new_id, off_thread};
use crate::worker_link::WorkerLink;

pub(super) struct Checked {
    pub(super) repo: Repository,
    pub(super) found: Option<RepositoryFound>,
    clone: Option<CloneRepository>,
}

impl Hub {
    pub(crate) async fn check_project_folder(self: &Arc<Self>, path: String) -> Result<ProjectFolder, ApiError> {
        let path = root_of(path).await?;
        self.with_project_worker(async move |worker| {
            let url = read_url(&worker, &path).await?;
            let github = url.as_ref().and_then(protocol::model::RepoUrl::on_github);
            Ok(ProjectFolder { path, has_address: url.is_some(), github })
        })
        .await
    }

    /// A failure in any row stops the plan before its first clone. Once cloning, try every remaining row so
    /// the person can see all failures and keep each checkout that succeeded.
    pub(super) async fn prepare_repositories(
        &self,
        plan: &ProjectAdd,
        id: &ProjectId,
        attempt: &Attempt,
        worker: Option<&WorkerLink>,
    ) -> Result<Vec<Checked>, ApiError> {
        let held = self.project_repositories(id).await?;
        let mut checked = Vec::<Checked>::new();
        for (index, choice) in plan.repositories.iter().enumerate() {
            attempt.step(index, RepositoryStep::Checking);
            let mut repo = Repository {
                id: new_id().into(),
                project_id: id.clone(),
                name: String::new(),
                short_name: None,
                origin: RepoOrigin::Unknown,
                link: Linking::NoAddress,
                rev: Rev::default(),
            };
            let result = match choice {
                RepositoryChoice::Folder { path } => self.folder(&mut repo, path, worker).await,
                RepositoryChoice::Github { id } => {
                    self.github_choice(&mut repo, RepositoryAsk::Id(id.clone())).await.map(Some)
                }
            };
            let found = match result {
                Ok(row) => row,
                Err(error) => {
                    attempt.failed(index, error);
                    continue;
                }
            };
            let duplicate = held.iter().chain(checked.iter().map(|c| &c.repo)).any(|r| same(r, &repo));
            if duplicate {
                attempt.failed(index, invalid(format!("{} is already in this project.", repo.name)));
                continue;
            }
            let needs_folder =
                matches!(repo.origin, RepoOrigin::Remote { .. }) && plan.clones.as_ref().is_some_and(|c| !c.managed);
            attempt.step(index, if needs_folder { RepositoryStep::Waiting } else { RepositoryStep::Ready });
            checked.push(Checked { repo, found, clone: None });
        }
        if checked.len() != plan.repositories.len() {
            return Ok(Vec::new());
        }
        if let Some(settings) = plan.clones.as_ref().filter(|c| !c.managed) {
            let parent = settings.folder.as_deref().ok_or_else(|| invalid("Choose a parent folder."))?;
            if !self.choose_folders(parent, &held, &mut checked, attempt, git(worker)?).await {
                return Ok(Vec::new());
            }
        }
        Self::clone_missing(checked, attempt, worker).await
    }

    /// Once every name is known, check all destinations before asking Git to write any of them.
    async fn choose_folders(
        &self,
        parent: &str,
        held: &[Repository],
        checked: &mut [Checked],
        attempt: &Attempt,
        worker: &WorkerLink,
    ) -> bool {
        let names = self.qualified_names(held, checked);
        let mut paths = held
            .iter()
            .chain(checked.iter().map(|row| &row.repo))
            .filter_map(|r| r.origin.checkout().map(str::to_owned))
            .collect::<BTreeSet<_>>();
        let mut failed = false;
        for (index, row) in checked.iter_mut().enumerate() {
            let name = names.get(&row.repo.id).unwrap_or(&row.repo.name);
            let (RepoOrigin::Remote { .. }, Some(found)) = (&row.repo.origin, &row.found) else {
                continue;
            };
            match choose_clone(parent, name, found, worker, &mut paths).await {
                Ok((origin, clone)) => {
                    if clone.is_none() {
                        attempt.step(index, RepositoryStep::Ready);
                    }
                    row.repo.origin = origin;
                    row.clone = clone;
                }
                Err(error) => {
                    failed = true;
                    attempt.failed(index, error);
                }
            }
        }
        !failed
    }

    async fn clone_missing(
        mut checked: Vec<Checked>,
        attempt: &Attempt,
        worker: Option<&WorkerLink>,
    ) -> Result<Vec<Checked>, ApiError> {
        let mut failed = false;
        for (index, row) in checked.iter_mut().enumerate() {
            let Some(clone) = row.clone.take() else { continue };
            attempt.step(index, RepositoryStep::Cloning);
            let result = tokio::time::timeout(Duration::from_mins(30), git(worker)?.call(clone))
                .await
                .unwrap_or_else(|_| Err(invalid("The clone took longer than 30 minutes.")));
            match result {
                Ok(_) => attempt.step(index, RepositoryStep::Ready),
                Err(e) => {
                    failed = true;
                    attempt.failed(index, e);
                }
            }
        }
        if failed {
            checked.clear();
        }
        Ok(checked)
    }

    async fn folder(
        &self,
        repo: &mut Repository,
        path: &str,
        worker: Option<&WorkerLink>,
    ) -> Result<Option<RepositoryFound>, ApiError> {
        let path = root_of(path.to_owned()).await?;
        Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("Choose a named folder."))?
            .clone_into(&mut repo.name);
        let Some(url) = read_url(git(worker)?, &path).await? else {
            repo.origin = RepoOrigin::Checkout { path };
            return Ok(None);
        };
        let mut found = None;
        repo.link = match url.on_github() {
            Some(repository) => match self.found_as_any(&RepositoryAsk::Named(repository.clone())).await {
                Ok(answer) => {
                    let link = RepoLink::Github { id: answer.id.clone(), by: AddressForm::of(&url) };
                    found = Some(answer);
                    Linking::Linked { link }
                }
                Err(_) => Linking::NotLinked { repository },
            },
            None => Linking::Linked { link: RepoLink::Plain { url: url.clone() } },
        };
        repo.origin = RepoOrigin::Linked { path, url };
        Ok(found)
    }

    async fn github_choice(&self, repo: &mut Repository, ask: RepositoryAsk) -> Result<RepositoryFound, ApiError> {
        let found = self.found_as_any(&ask).await?;
        let url = found.said.https.clone();
        found.said.repository.as_str().rsplit('/').next().unwrap_or_default().clone_into(&mut repo.name);
        repo.link = Linking::Linked { link: RepoLink::Github { id: found.id.clone(), by: AddressForm::Https } };
        repo.origin = RepoOrigin::Remote { url };
        Ok(found)
    }
}

async fn choose_clone(
    parent: &str,
    name: &str,
    found: &RepositoryFound,
    worker: &WorkerLink,
    paths: &mut BTreeSet<String>,
) -> Result<(RepoOrigin, Option<CloneRepository>), ApiError> {
    let url = &found.said.https;
    let (path, existing) = destination(parent, name).await?;
    if !paths.insert(path.clone()) {
        return Err(invalid(format!("{path} is already in this project.")));
    }
    let clone = if existing {
        let current = read_url(worker, &path).await?;
        if current.as_ref() != Some(url)
            && current.as_ref().and_then(protocol::model::RepoUrl::on_github).as_ref() != Some(&found.said.repository)
        {
            return Err(invalid(format!("{path} already exists and has a different origin.")));
        }
        None
    } else {
        Some(CloneRepository { path: path.clone(), url: url.clone() })
    };
    Ok((RepoOrigin::Linked { path, url: url.clone() }, clone))
}

async fn root_of(path: String) -> Result<String, ApiError> {
    let root = off_thread(move || find_repo_root(Path::new(&path))).await?;
    root.into_os_string().into_string().map_err(|_| invalid("Choose a folder whose path is valid UTF-8."))
}

pub(super) fn same(a: &Repository, b: &Repository) -> bool {
    a.origin.checkout().is_some_and(|path| Some(path) == b.origin.checkout())
        || a.link.github().is_some_and(|id| Some(id) == b.link.github())
        || a.origin.url().is_some_and(|url| Some(url) == b.origin.url())
}

fn git(worker: Option<&WorkerLink>) -> Result<&WorkerLink, ApiError> {
    worker.ok_or_else(|| invalid("No local worker for this folder."))
}

async fn read_url(worker: &WorkerLink, path: &str) -> Result<Option<protocol::model::RepoUrl>, ApiError> {
    let read = worker.call(ReadRepoUrl { path: path.to_owned() });
    Ok(tokio::time::timeout(Duration::from_secs(10), read).await.map_err(|_| invalid("Git didn't answer."))??.url)
}

async fn destination(parent: &str, name: &str) -> Result<(String, bool), ApiError> {
    if !Path::new(parent).is_absolute() || Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name) {
        return Err(invalid("Choose a parent folder."));
    }
    let parent = PathBuf::from(parent);
    let name = name.to_owned();
    off_thread(move || {
        let folder = parent
            .canonicalize()
            .ok()
            .filter(|p| p.is_dir())
            .ok_or_else(|| invalid("Choose an existing parent folder."))?;
        let path = folder.join(name);
        let exists = match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() && path.join(".git").exists() => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            _ => return Err(invalid(format!("{} is already in use.", path.display()))),
        };
        Ok((path.to_string_lossy().into_owned(), exists))
    })
    .await
}

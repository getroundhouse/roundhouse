use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use github::{RepositoryAsk, RepositoryFound};
use protocol::client::ApiError;
use protocol::client::records::{FolderState, ProjectAdd, ProjectFolder, RepositoryStep};
use protocol::model::{AddressForm, Linking, ProjectId, RepoLink, RepoOrigin, Repository, Rev};
use protocol::worker::{CloneRepository, ReadRepoUrl};

use super::adding::{Attempt, invalid};
use crate::hub::repos::find_repo_root;
use crate::hub::{Counted, Hub, new_id, off_thread};
use crate::worker_link::WorkerLink;

pub(super) struct Checked {
    pub(super) repo: Repository,
    pub(super) found: Option<RepositoryFound>,
    pub(super) clone: Option<CloneRepository>,
    pub(super) work: super::creating::Work,
}

impl Hub {
    pub(crate) async fn check_project_folder(self: &Arc<Self>, path: String) -> Result<ProjectFolder, ApiError> {
        let permit = self
            .additions
            .previews
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| crate::error::internal("project previews closed"))?;
        let hub = self.clone();
        let count = Counted::request(&hub);
        // Once started, finish stopping the worker and removing its instance even if the query goes away.
        tokio::spawn(async move {
            let _held = (permit, count);
            hub.inspect_project_folder(path).await
        })
        .await
        .map_err(|_| crate::error::internal("project preview stopped"))?
    }

    async fn inspect_project_folder(self: &Arc<Self>, path: String) -> Result<ProjectFolder, ApiError> {
        let (folder, root) = off_thread(move || crate::hub::repos::folder_and_root(Path::new(&path))).await?;
        let Some(root) = root else {
            return Ok(ProjectFolder {
                path: folder_text(folder)?,
                has_address: false,
                github: None,
                state: Some(FolderState::OutsideGit),
            });
        };
        let path = folder_text(root)?;
        self.with_project_worker(async move |worker| {
            let inspect = worker.call(protocol::worker::InspectRepository { path: path.clone() });
            let details = tokio::time::timeout(Duration::from_secs(10), inspect)
                .await
                .map_err(|_| invalid("Git didn't answer."))??;
            let github = details.url.as_ref().and_then(protocol::model::RepoUrl::on_github);
            let state = if details.empty { FolderState::NoCommits } else { FolderState::HasCommits };
            Ok(ProjectFolder { path, has_address: details.url.is_some(), github, state: Some(state) })
        })
        .await
    }

    /// Check every row before creating repositories, setting up Git or cloning. After that, try each row so
    /// the person can see all failures and retry without repeating work that succeeded.
    pub(super) async fn prepare_repositories(
        &self,
        plan: &ProjectAdd,
        id: &ProjectId,
        attempt: &Attempt,
        worker: Option<&WorkerLink>,
    ) -> Result<Vec<Checked>, ApiError> {
        let held = self.all_project_repositories(id).await?;
        let mut checked = Vec::<Checked>::new();
        let owners = super::owners::Owners::default();
        for (index, choice) in plan.repositories.iter().enumerate() {
            attempt.step(index, RepositoryStep::Checking);
            let repo = Repository {
                detached: false,
                id: new_id().into(),
                project_id: id.clone(),
                name: String::new(),
                short_name: None,
                origin: RepoOrigin::Unknown,
                link: Linking::NoAddress,
                rev: Rev::default(),
            };
            let mut row = Checked { repo, found: None, clone: None, work: super::creating::Work::default() };
            if let Err(error) = self.check_choice(&mut row, choice, plan, &held, &owners, worker).await {
                attempt.failed(index, error);
                continue;
            }
            if let Some(previous) = held.iter().find(|r| r.detached && same(r, &row.repo)) {
                // The ID connects archived workspaces. The new selection determines where future ones start.
                row.repo.id.clone_from(&previous.id);
            }
            let repo = &row.repo;
            let duplicate =
                held.iter().any(|r| r.id != repo.id && same(r, repo)) || checked.iter().any(|c| same(&c.repo, repo));
            if duplicate {
                attempt.failed(index, invalid(format!("{} is already in this project.", repo.name)));
                continue;
            }
            let needs_folder =
                matches!(repo.origin, RepoOrigin::Remote { .. }) && plan.clones.as_ref().is_some_and(|c| !c.managed);
            attempt.step(
                index,
                if needs_folder || row.work.needed() { RepositoryStep::Waiting } else { RepositoryStep::Ready },
            );
            checked.push(row);
        }
        if checked.len() != plan.repositories.len() {
            return Ok(Vec::new());
        }
        let held = held.into_iter().filter(|r| !checked.iter().any(|c| c.repo.id == r.id)).collect::<Vec<_>>();
        if let Some(settings) = plan.clones.as_ref().filter(|c| !c.managed) {
            let parent = settings.folder.as_deref().ok_or_else(|| invalid("Choose a parent folder."))?;
            if !self.choose_folders(parent, &held, &mut checked, attempt, git(worker)?).await {
                return Ok(Vec::new());
            }
        }
        Ok(self.make_missing(checked, plan, attempt, worker).await)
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
            let RepoOrigin::Remote { url } = &row.repo.origin else {
                continue;
            };
            match choose_clone(parent, name, url, row.work.creating(), worker, &mut paths).await {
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

    async fn make_missing(
        &self,
        mut checked: Vec<Checked>,
        plan: &ProjectAdd,
        attempt: &Attempt,
        worker: Option<&WorkerLink>,
    ) -> Vec<Checked> {
        let mut failed = false;
        for (index, row) in checked.iter_mut().enumerate() {
            if row.clone.is_none() && !row.work.needed() {
                continue;
            }
            attempt.step(index, RepositoryStep::Cloning);
            match self.make_row(row, attempt, index, &plan.repositories[index], worker).await {
                Ok(()) => attempt.step(index, RepositoryStep::Ready),
                Err(e) => {
                    failed = true;
                    attempt.failed(index, e);
                }
            }
        }
        if failed {
            checked.clear();
        }
        checked
    }

    pub(super) async fn folder(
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

    pub(super) async fn github_choice(
        &self,
        repo: &mut Repository,
        ask: RepositoryAsk,
    ) -> Result<RepositoryFound, ApiError> {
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
    url: &protocol::model::RepoUrl,
    creating: bool,
    worker: &WorkerLink,
    paths: &mut BTreeSet<String>,
) -> Result<(RepoOrigin, Option<CloneRepository>), ApiError> {
    let (path, existing) = destination(parent, name).await?;
    if !paths.insert(path.clone()) {
        return Err(invalid(format!("{path} is already in this project.")));
    }
    let clone = if existing {
        if creating {
            return Err(invalid(format!("{path} is already in use.")));
        }
        let current = read_url(worker, &path).await?;
        if current.as_ref() != Some(url)
            && current.as_ref().and_then(protocol::model::RepoUrl::on_github) != url.on_github()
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
    folder_text(root)
}

pub(super) fn folder_text(root: PathBuf) -> Result<String, ApiError> {
    root.into_os_string().into_string().map_err(|_| invalid("Choose a folder whose path is valid UTF-8."))
}

pub(super) fn same(a: &Repository, b: &Repository) -> bool {
    a.origin.checkout().is_some_and(|path| Some(path) == b.origin.checkout())
        || a.link.github().is_some_and(|id| Some(id) == b.link.github())
        || a.origin.url().zip(b.origin.url()).is_some_and(|(a, b)| {
            a == b || a.on_github().zip(b.on_github()).is_some_and(|(a, b)| a.as_str().eq_ignore_ascii_case(b.as_str()))
        })
}

pub(super) fn git(worker: Option<&WorkerLink>) -> Result<&WorkerLink, ApiError> {
    worker.ok_or_else(|| invalid("No local worker for this folder."))
}

pub(super) async fn read_url(worker: &WorkerLink, path: &str) -> Result<Option<protocol::model::RepoUrl>, ApiError> {
    let read = worker.call(ReadRepoUrl { path: path.to_owned() });
    Ok(tokio::time::timeout(Duration::from_secs(10), read).await.map_err(|_| invalid("Git didn't answer."))??.url)
}

pub(super) async fn destination(parent: &str, name: &str) -> Result<(String, bool), ApiError> {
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

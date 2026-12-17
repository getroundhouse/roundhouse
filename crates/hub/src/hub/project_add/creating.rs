use std::path::Path;
use std::time::Duration;

use github::{RepositoryAsk, RepositoryFound};
use protocol::client::github_repositories::RepositoryVisibility;
use protocol::client::records::{GithubTarget, NewGithub, ProjectAdd, RepositoryChoice};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AddressForm, Linking, RepoLink, RepoOrigin, RepoUrl, Repository};
use protocol::worker::{InitRepository, LinkRepository};

use super::adding::{Attempt, invalid};
use super::checking::{Checked, destination, folder_text, git, read_url};
use super::owners::Owners;
use crate::hub::{Hub, off_thread};
use crate::worker_link::WorkerLink;

/// Initializing a repository only writes local metadata.
const INIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Linking may have to fetch history from GitHub.
const LINK_TIMEOUT: Duration = Duration::from_mins(2);
/// A large checkout over a slow connection can take many minutes.
const CLONE_TIMEOUT: Duration = Duration::from_mins(30);

/// Keep GitHub's owner ID on the hub. The client only chooses from the names it saw.
struct Creation {
    spec: NewGithub,
    owner: github::Owner,
}

#[derive(Default)]
pub(super) struct Work {
    create: Option<Creation>,
    init: Option<InitRepository>,
    link: bool,
}

impl Work {
    pub(super) fn needed(&self) -> bool {
        self.create.is_some() || self.init.is_some() || self.link
    }

    pub(super) fn creating(&self) -> bool {
        self.create.is_some()
    }
}

impl Hub {
    pub(super) async fn check_choice(
        &self,
        row: &mut Checked,
        choice: &RepositoryChoice,
        plan: &ProjectAdd,
        held: &[Repository],
        owners: &Owners,
        worker: Option<&WorkerLink>,
    ) -> Result<(), ApiError> {
        let repo = &mut row.repo;
        match choice {
            RepositoryChoice::Folder { path } => row.found = self.folder(repo, path, worker).await?,
            RepositoryChoice::Github { id } => {
                row.found = Some(self.github_choice(repo, RepositoryAsk::Id(id.clone())).await?);
            }
            RepositoryChoice::NewLocal { name } => {
                let parent = plan
                    .clones
                    .as_ref()
                    .and_then(|s| s.folder.as_deref())
                    .ok_or_else(|| invalid("Choose a parent folder."))?;
                if name.trim().is_empty() || name.eq_ignore_ascii_case(".git") || name.chars().any(char::is_control) {
                    return Err(invalid("Choose a repository name."));
                }
                let (path, exists) = destination(parent, name).await?;
                if exists {
                    return Err(invalid(format!("{path} is already in use.")));
                }
                repo.name.clone_from(name);
                repo.origin = RepoOrigin::Checkout { path: path.clone() };
                row.work.init = Some(InitRepository { path, existing: false });
            }
            RepositoryChoice::NewGithub { create } => {
                let (creation, url) = self.check_creation(create, owners).await?;
                row.work.create = Some(creation);
                create.repository.as_str().rsplit('/').next().unwrap_or_default().clone_into(&mut repo.name);
                repo.origin = RepoOrigin::Remote { url };
            }
            RepositoryChoice::SetUpFolder { path, initialize, repository, github } => {
                let current = check_folder(path.clone(), *initialize, row, git(worker)?).await?;
                if let Some(id) = repository {
                    let stored = held
                        .iter()
                        .find(|r| !r.detached && &r.id == id && r.origin.checkout() == row.repo.origin.checkout())
                        .ok_or_else(|| invalid("This folder is no longer in the project."))?;
                    if github.is_none() || *initialize || stored.origin.url().is_some() {
                        return Err(invalid("Only a local repository can be linked."));
                    }
                    row.repo = stored.clone();
                }
                if let Some(target) = github {
                    self.check_link(row, target, current, owners).await?;
                } else if !initialize {
                    return Err(invalid("Choose a GitHub repository."));
                }
            }
        }
        Ok(())
    }

    async fn check_creation(&self, spec: &NewGithub, owners: &Owners) -> Result<(Creation, RepoUrl), ApiError> {
        let name = &spec.repository;
        let (_, owner) = owners
            .available(self)
            .await?
            .iter()
            .find(|(id, owner)| *id == spec.account && name.owner().eq_ignore_ascii_case(owner.login.as_str()))
            .ok_or_else(|| invalid("Choose an available GitHub owner."))?;
        if spec.visibility == RepositoryVisibility::Internal && !owner.internal {
            return Err(invalid("That owner can't create an internal repository."));
        }
        match self.found_as_any(&RepositoryAsk::Named(name.clone())).await {
            Ok(_) => return Err(invalid(format!("{name} already exists on GitHub."))),
            Err(error) if error.code == ErrorCode::NotFound => {}
            Err(error) => return Err(error),
        }
        let url =
            RepoUrl::try_from(format!("https://github.com/{name}")).map_err(|_| invalid("Invalid GitHub name."))?;
        Ok((Creation { spec: spec.clone(), owner: owner.clone() }, url))
    }

    async fn check_link(
        &self,
        row: &mut Checked,
        target: &GithubTarget,
        current: Option<RepoUrl>,
        owners: &Owners,
    ) -> Result<(), ApiError> {
        let url = match target {
            GithubTarget::Existing { id } => {
                let found = self.found_as_any(&RepositoryAsk::Id(id.clone())).await?;
                let url = found.said.https.clone();
                row.repo.link = github_link(&found);
                row.found = Some(found);
                url
            }
            GithubTarget::New { create } => {
                let (creation, url) = self.check_creation(create, owners).await?;
                row.work.create = Some(creation);
                url
            }
        };
        if let Some(address) = current
            && (row.work.creating() || address.on_github() != url.on_github())
        {
            return Err(invalid("This folder already has a different origin."));
        }
        let path = row.repo.origin.checkout().ok_or_else(|| invalid("Choose a local folder."))?.to_owned();
        row.repo.origin = RepoOrigin::Linked { path, url };
        row.work.link = true;
        Ok(())
    }

    pub(super) async fn make_row(
        &self,
        row: &mut Checked,
        attempt: &Attempt,
        index: usize,
        choice: &RepositoryChoice,
        worker: Option<&WorkerLink>,
    ) -> Result<(), ApiError> {
        let mut retry = choice.clone();
        if let Some(Creation { spec, owner }) = row.work.create.take() {
            let logins = self.github_logins.clone();
            let clock = self.clock().clone();
            let token = off_thread(move || logins.reader(&spec.account, clock.now_ms()))
                .await?
                .ok_or_else(|| invalid("Sign in to the selected GitHub account again."))?;
            let found = self.github.create_repository(&token, &owner, &spec.repository, spec.visibility).await?;
            let id = found.id.clone();
            if let RepositoryChoice::SetUpFolder { github, .. } = &mut retry {
                *github = Some(GithubTarget::Existing { id });
            } else {
                retry = RepositoryChoice::Github { id };
            }
            attempt.prepared(index, retry.clone());
            row.repo.link = github_link(&found);
            row.found = Some(found);
        }
        if let Some(init) = row.work.init.take() {
            let path = init.path.clone();
            tokio::time::timeout(INIT_TIMEOUT, git(worker)?.call(init))
                .await
                .map_err(|_| invalid("Git didn't finish setting up the folder."))??;
            if let RepositoryChoice::SetUpFolder { initialize, github: Some(_), .. } = &mut retry {
                *initialize = false;
            } else {
                retry = RepositoryChoice::Folder { path };
            }
            attempt.prepared(index, retry);
        }
        if row.work.link
            && let RepoOrigin::Linked { path, url } = &row.repo.origin
        {
            let call = LinkRepository { path: path.clone(), url: url.clone() };
            tokio::time::timeout(LINK_TIMEOUT, git(worker)?.call(call))
                .await
                .map_err(|_| invalid("Linking the repository timed out."))??;
        }
        if let Some(clone) = row.clone.take() {
            tokio::time::timeout(CLONE_TIMEOUT, git(worker)?.call(clone))
                .await
                .map_err(|_| invalid("The clone took longer than 30 minutes."))??;
        }
        Ok(())
    }
}

fn github_link(found: &RepositoryFound) -> Linking {
    Linking::Linked { link: RepoLink::Github { id: found.id.clone(), by: AddressForm::Https } }
}

async fn check_folder(
    path: String,
    initialize: bool,
    row: &mut Checked,
    worker: &WorkerLink,
) -> Result<Option<RepoUrl>, ApiError> {
    let (folder, root) = off_thread(move || crate::hub::repos::folder_and_root(Path::new(&path))).await?;
    if initialize && root.is_some() {
        return Err(invalid("The folder is now in Git. Choose it again."));
    }
    if !initialize && root.as_ref() != Some(&folder) {
        return Err(invalid("The repository has moved. Choose its folder again."));
    }
    folder
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Choose a named folder."))?
        .clone_into(&mut row.repo.name);
    let path = folder_text(folder)?;
    row.repo.origin = RepoOrigin::Checkout { path: path.clone() };
    if initialize {
        row.work.init = Some(InitRepository { path, existing: true });
        Ok(None)
    } else {
        read_url(worker, &path).await
    }
}

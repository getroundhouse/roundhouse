use github::{Leaving, RepositoryAnswer, RepositoryAsk, RepositoryFound};
use protocol::client::records::RepoToAdd;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AddressForm, Project, ProjectId, RepoLink, RepoUrl};

use crate::hub::{GithubRepository, Hub, new_id, off_thread};

impl Hub {
    /// Adding the same again returns the first record.
    pub(crate) async fn repo_add_linked(&self, asked: RepoToAdd) -> Result<Project, ApiError> {
        let (ask, typed) = match asked {
            RepoToAdd::Github { id } => (RepositoryAsk::Id(id), None),
            RepoToAdd::Address { url } => {
                let Some(repository) = url.on_github() else {
                    let name = name_in(&url);
                    return self.add_linked(name, url.clone(), RepoLink::Plain { url }).await;
                };
                (RepositoryAsk::Named(repository), Some(url))
            }
        };
        let found = self.found_as_any(&ask).await?;
        // One picked from GitHub's list was found by no address, so it's taken as found by HTTPS, which every machine
        // can reach a public repository by. *Unconfirmed.*
        let (url, by) = match typed {
            Some(url) => {
                let by = AddressForm::of(&url);
                (url, by)
            }
            None => (found.said.https.clone(), AddressForm::Https),
        };
        let RepositoryFound { id, said } = found;
        let name = said.repository.as_str().rsplit('/').next().unwrap_or_default().to_owned();
        let link = RepoLink::Github { id: id.clone(), by };
        let _adding = self.links.adding.lock().await;
        // First, so a client that's told of the project has what it's called.
        self.observation_read::<GithubRepository>(id, said, self.now_ms()).await;
        self.add_linked(name, url, link).await
    }

    async fn add_linked(&self, name: String, url: RepoUrl, link: RepoLink) -> Result<Project, ApiError> {
        let id = ProjectId::from(new_id());
        let repo = self
            .blocking(move |store| {
                store.add_linked_project(&id, &new_id().into(), &name, &url, &link, store.clock().now_ms())
            })
            .await?;
        self.announce_added_project(&repo).await?;
        self.links.read.notify_one();
        Ok(repo)
    }

    /// `NotFound` when no account can see it, and `Unavailable` with no account to ask as, or when GitHub failed for
    /// one and none found it.
    pub(in crate::hub) async fn found_as_any(&self, ask: &RepositoryAsk) -> Result<RepositoryFound, ApiError> {
        let (logins, clock) = (std::sync::Arc::clone(&self.github_logins), self.clock().clone());
        let readers = off_thread(move || logins.readers(clock.now_ms())).await?;
        if readers.is_empty() {
            let message = "no GitHub account is connected to find the repository as; connect one in Settings first";
            return Err(ApiError::new(ErrorCode::Unavailable, message));
        }
        let mut failed = None;
        for (_, token) in &readers {
            let read = self.github.read_repositories(token, std::slice::from_ref(ask), Leaving::Nothing).await;
            match read.answers.into_iter().next() {
                Some(Ok(RepositoryAnswer::Found(found))) => return Ok(found),
                Some(Ok(RepositoryAnswer::NotFound { .. })) => {}
                Some(Err(e)) => failed = Some(e),
                None => failed = Some(ApiError::new(ErrorCode::Unavailable, "GitHub said nothing of the repository")),
            }
        }
        Err(match failed {
            Some(e) => ApiError::new(ErrorCode::Unavailable, e.message),
            None => {
                ApiError::new(ErrorCode::NotFound, "GitHub has no such repository that any connected account can see")
            }
        })
    }
}

/// What a project added by `url` is called: the last part of its path, without `.git`, as `git clone` names its
/// folder, such as `project` for `https://gitlab.com/ada/project.git`.
fn name_in(url: &RepoUrl) -> String {
    let path = url.as_str().trim_end_matches('/');
    let last = path.rsplit(['/', ':']).next().unwrap_or(path);
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

#[cfg(test)]
pub(super) fn named_for(url: &str) -> String {
    name_in(&RepoUrl::try_from(url.to_owned()).unwrap_or_else(|_| panic!("{url}")))
}

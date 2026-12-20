use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    AddressForm, GithubRepositoryName, GithubRepositorySaid, Linking, ProviderName, RepoLink, RepoUrl, Repository,
    Unlinked,
};

use crate::hub::{GithubRepository, Hub, RepositoryUnlinked};

impl Hub {
    fn github_said_of(&self, repo: &Repository) -> Option<GithubRepositorySaid> {
        self.observation_value::<GithubRepository>(repo.link.github()?)
    }

    /// What GitHub calls it now, after any rename. `None` for one linked to none, or that GitHub hasn't said of.
    pub(crate) fn github_name_of(&self, repo: &Repository) -> Option<GithubRepositoryName> {
        Some(self.github_said_of(repo)?.repository)
    }

    /// The address to clone `repo` from: over HTTPS where Roundhouse sets up GitHub, which sends GitHub's SSH addresses
    /// over HTTPS anyway, and otherwise in the form the link was found by, since a machine left to its own git login
    /// may have a login for only one.
    pub(crate) fn clone_url_of(&self, repo: &Repository, provider: &ProviderName) -> Result<RepoUrl, ApiError> {
        let name = &repo.name;
        let link = match &repo.link {
            Linking::Linked { link } => link,
            Linking::NotLinked { repository } => {
                let why = self.observation_value::<RepositoryUnlinked>(&repo.id);
                let message =
                    format!("{name} isn't linked to {repository} on GitHub, since {}", unlinked(why.as_ref()));
                return Err(ApiError::new(ErrorCode::Unavailable, message));
            }
            Linking::NoAddress => {
                let message = format!("{name} has no address to clone, since its checkout's origin has none");
                return Err(ApiError::new(ErrorCode::Unavailable, message));
            }
            Linking::Unknown => {
                let message = format!("{name} is linked in a way this hub doesn't know");
                return Err(ApiError::new(ErrorCode::Unavailable, message));
            }
        };
        let by = match link {
            RepoLink::Plain { url } => return Ok(url.clone()),
            RepoLink::Github { by, .. } => *by,
            RepoLink::Unknown => {
                let message = format!("{name} is linked to a host this hub doesn't know");
                return Err(ApiError::new(ErrorCode::Unavailable, message));
            }
        };
        let said = self.github_said_of(repo).ok_or_else(|| {
            let message = format!("GitHub hasn't said where {name}'s repository is yet; try again in a minute");
            ApiError::new(ErrorCode::Unavailable, message)
        })?;
        Ok(github_clone(said, by, self.leaves_github_to_machine(provider)))
    }
}

pub(super) fn github_clone(said: GithubRepositorySaid, by: AddressForm, left_to_machine: bool) -> RepoUrl {
    if by == AddressForm::Ssh && left_to_machine { said.ssh } else { said.https }
}

/// A clause to follow "since". `None` while the hub hasn't asked.
fn unlinked(why: Option<&Unlinked>) -> String {
    let Some(why) = why else { return "the hub hasn't asked GitHub yet".to_owned() };
    match why {
        Unlinked::NoAccount => "no GitHub account is connected to ask GitHub as".to_owned(),
        Unlinked::NotFound { .. } => "GitHub has no such repository that any connected account can see".to_owned(),
        Unlinked::CouldntTell { why } => format!("GitHub couldn't say which repository it is ({why})"),
        Unlinked::Unknown => "of something this hub doesn't know".to_owned(),
    }
}

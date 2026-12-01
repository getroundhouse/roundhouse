//! GitHub showing the default no repository where a workspace's branch's pull requests are, which says nothing of
//! whether the branch has one.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubLoginKind, GithubRepositoryName, RepositoryUnseen, WorkspaceId};
use tracing::warn;

use super::recording::Found;
use crate::github_logins::DefaultCredential;
use crate::hub::Hub;
use crate::hub::github_observed::Heard;
use crate::hub::observations::WorkspaceRepositoryUnseen;

#[derive(Clone, Debug)]
pub(in crate::hub::pull_requests) enum OwnUnread {
    /// GitHub showed the default no repository `repository`, saying `said`.
    Unseen {
        repository: GithubRepositoryName,
        said: String,
    },
    Failed(ApiError),
    NotKnown,
}

impl OwnUnread {
    pub(in crate::hub::pull_requests) fn error(&self) -> ApiError {
        match self {
            Self::Unseen { said, .. } => github::HeadsUnread::Unseen { said: said.clone() }.error(),
            Self::Failed(error) => error.clone(),
            Self::NotKnown => ApiError::new(
                ErrorCode::Unavailable,
                "which branch the workspace has checked out isn't known until its worker says, so its pull request \
                 can't be read",
            ),
        }
    }
}

impl From<ApiError> for OwnUnread {
    fn from(error: ApiError) -> Self {
        Self::Failed(error)
    }
}

impl Hub {
    /// `None` once a read has found its pull request, or that it has none, since.
    pub(crate) fn unseen_of(&self, id: &WorkspaceId) -> Option<RepositoryUnseen> {
        self.observations.value_of::<WorkspaceRepositoryUnseen>(id).flatten()
    }

    /// A read that failed otherwise heard nothing of it.
    pub(in crate::hub::pull_requests) async fn heard_of_repository(&self, read: &Result<Found, OwnUnread>) -> Heard {
        match read {
            Ok(_) => Heard::Seen,
            Err(OwnUnread::Unseen { repository, said }) => {
                self.unseen_as_default(repository, said).await.map_or(Heard::Nothing, Heard::Unseen)
            }
            Err(OwnUnread::Failed(_) | OwnUnread::NotKnown) => Heard::Nothing,
        }
    }

    /// `None` while there's no default that can be used, which a read needs.
    async fn unseen_as_default(&self, repository: &GithubRepositoryName, said: &str) -> Option<RepositoryUnseen> {
        let DefaultCredential::Account { account, username, installation, .. } = self.git_credential().borrow().clone()
        else {
            return None;
        };
        let record = self.blocking(move |store| store.github_account(&account)).await;
        let login = match record {
            Ok(record) => record.and_then(|record| record.held_login).map_or(GithubLoginKind::Unknown, |held| held.how),
            Err(e) => {
                warn!(
                    name: "github.default_login_unread",
                    error = e.message,
                    "Couldn't read how the default's login is held"
                );
                GithubLoginKind::Unknown
            }
        };
        let approve_at = (login == GithubLoginKind::SignIn).then(|| self.github.app_page());
        Some(RepositoryUnseen {
            repository: repository.clone(),
            username,
            login,
            installation,
            said: said.to_string(),
            approve_at,
        })
    }
}

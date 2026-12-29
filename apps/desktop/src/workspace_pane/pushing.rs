use protocol::model::{GithubRepositoryName, InstalledApp, Reach};

use crate::github_app_pages::{install_page, installed_on_owner};
use crate::warnings::sentence;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Said {
    pub(super) wrong: String,
    /// GitHub's words, if it gave any, and what to do.
    pub(super) then: String,
    /// When what to do is done there.
    pub(super) install_at: Option<String>,
}

/// Uncertain reach stays quiet. A failed push can still say why.
pub(super) fn said(reach: &Reach) -> Option<Said> {
    let (repository, username, installation, why) = match reach {
        Reach::Refused { repository, username, installation, reason } => {
            (repository, username, installation, sentence(reason))
        }
        Reach::NotFound { repository, username, installation } => (
            repository,
            username,
            installation,
            format!("GitHub couldn’t find this repository for {username}. Check where origin pushes."),
        ),
        Reach::TokenRefused { repository, username, installation } => {
            let why = if installation.is_some() {
                "GitHub rejected the app’s token."
            } else {
                "GitHub rejected the token."
            };
            (repository, username, installation, why.to_string())
        }
        Reach::Blocked { repository, reason } => {
            let wrong = format!("Push blocked for {repository}");
            return Some(Said { wrong, then: sentence(reason), install_at: None });
        }
        Reach::Pushes { .. } | Reach::CouldntTell { .. } | Reach::NotOnGithub | Reach::Unknown => return None,
    };
    let wrong = format!("{username} can’t push to {repository}");
    let (advice, install_at) = match installation {
        Some(app) => for_app(repository, app, matches!(reach, Reach::TokenRefused { .. })),
        None => {
            let owner = repository.owner();
            let advice = match reach {
                Reach::TokenRefused { .. } => {
                    format!("Reconnect {username} or choose another account for this project.")
                }
                Reach::NotFound { .. } => format!("Ask {owner} for access or choose another account."),
                _ => format!(
                    "Ask {owner} to grant access or approve Roundhouse, or choose another account for this project."
                ),
            };
            (advice, None)
        }
    };
    Some(Said { wrong, then: format!("{why} {advice}"), install_at })
}

/// An app can be given access only on the owner it's installed on.
fn for_app(repository: &GithubRepositoryName, app: &InstalledApp, reconnect: bool) -> (String, Option<String>) {
    let owner = repository.owner();
    let InstalledApp { on, slug } = app;
    if !installed_on_owner(repository, on) {
        return (format!("The app is installed only on {on}. Choose a GitHub account with access to {owner}."), None);
    }
    let then = if reconnect {
        format!("Reinstall it on {owner} and reconnect it, or choose another account.")
    } else {
        "Give the app access to this repository or choose another account for this project.".to_string()
    };
    (then, Some(install_page(Some(slug))))
}

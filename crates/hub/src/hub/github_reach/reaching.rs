use protocol::model::{GithubRepositoryName, GithubUsername, InstalledApp, Reach, Unlinked};

use crate::github_logins::DefaultCredential;
use github::{Github, PushAnswer};

/// Which repository on GitHub a repository's pushes go to, as the check of reach knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PushesTo {
    /// The one it's linked to, as GitHub last called it, which the check asks GitHub of.
    Linked(GithubRepositoryName),
    /// `repository`, which its address names, and which it isn't linked to, for `why`, `None` while the hub hasn't
    /// asked. Nothing of GitHub's works for it until it's linked, so the check asks GitHub nothing of it, and says what
    /// a push meets only where that's known without asking, as [`unlinked`] says.
    Unlinked { repository: GithubRepositoryName, why: Option<Unlinked> },
    /// None on GitHub.
    Nowhere,
}

/// What a push to where `pushes_to` says meets as `default`: GitHub's answer, for an account's, to a linked one, as
/// [`Github::push_reach`] says, asked with the username and token git gives GitHub, and naming the account as GitHub
/// knows it, and otherwise what the default says without asking, since the hub holds no token for each machine's own
/// login, and a block is what every push meets. Not on GitHub, for none, whatever the default. It's what a push meets
/// on a provider where Roundhouse sets up GitHub, whose workers send even a push to GitHub's SSH addresses through the
/// default, so where a checkout's own pushes go doesn't change it. Returns whether it's GitHub's answer to this check.
pub(super) async fn reach(github: &Github, pushes_to: PushesTo, default: &DefaultCredential) -> (Reach, bool) {
    let (repository, unlinked_for) = match pushes_to {
        PushesTo::Linked(repository) => (repository, None),
        PushesTo::Unlinked { repository, why } => (repository, Some(why)),
        PushesTo::Nowhere => return (Reach::NotOnGithub, false),
    };
    let (credential, username, installation) = match default {
        DefaultCredential::Account { credential, username, installation, .. } => {
            (credential, username.clone(), installation.clone())
        }
        DefaultCredential::NoAccount { reason } | DefaultCredential::Blocked { reason, .. } => {
            return (Reach::Blocked { repository, reason: reason.clone() }, false);
        }
        // Which the check of reach checks nothing with, since it can't name the account. Can't tell, were it asked.
        DefaultCredential::Unnamed { reason, .. } => {
            return (Reach::CouldntTell { repository, why: reason.clone() }, false);
        }
    };
    if let Some(why) = unlinked_for {
        return (unlinked(repository, username, installation, why), false);
    }
    let reach = match github.push_reach(&repository, credential).await {
        Ok(PushAnswer::Takes) => Reach::Pushes { repository, username },
        Ok(PushAnswer::Refused(reason)) => Reach::Refused { repository, username, reason, installation },
        Ok(PushAnswer::NotFound) => Reach::NotFound { repository, username, installation },
        Ok(PushAnswer::TokenRefused) => Reach::TokenRefused { repository, username, installation },
        Err(e) => Reach::CouldntTell { repository, why: e.message },
    };
    (reach, true)
}

/// What a push to `repository`, which isn't linked, for `why`, meets as `username`, the default, which is an account
/// whose login can be used. Where no connected account can see it, nor can the default, which is one of them, so
/// GitHub has no such repository it can see, as it said as the hub asked which repository it is. Otherwise it can't be
/// told without asking GitHub of it: GitHub failed as the hub asked, or the hub hasn't asked as the default yet.
fn unlinked(
    repository: GithubRepositoryName,
    username: GithubUsername,
    installation: Option<InstalledApp>,
    why: Option<Unlinked>,
) -> Reach {
    match why {
        Some(Unlinked::NotFound { .. }) => Reach::NotFound { repository, username, installation },
        Some(Unlinked::CouldntTell { why }) => Reach::CouldntTell { repository, why },
        Some(Unlinked::NoAccount | Unlinked::Unknown) | None => {
            let why = "the hub hasn't asked GitHub which repository it is as the default".to_owned();
            Reach::CouldntTell { repository, why }
        }
    }
}

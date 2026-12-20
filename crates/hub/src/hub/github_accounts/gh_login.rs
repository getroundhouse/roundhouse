use std::sync::Arc;

use github::TokenOwner;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GhLogin, GhLoginWorks, GithubAccount, GithubToken, GithubUser, GithubUsername, MachineLogins};
use tracing::warn;

use super::super::{Hub, off_thread};
use crate::gh::{GhRead, GhTokens};
use crate::github_logins::{GhSaid, NoGhLogin};

struct GhAsked {
    username: Option<GithubUsername>,
    said: Said,
}

/// `owner` is who GitHub said the token is, when it was asked rather than known from the last read.
enum Said {
    Works { user: GithubUser, token: GithubToken, owner: Option<TokenOwner> },
    NoLogin(NoGhLogin),
    Unread(String),
}

impl Said {
    fn said(self) -> GhSaid {
        match self {
            Said::Works { user, token, .. } => GhSaid::Works { user, token },
            Said::NoLogin(why) => GhSaid::NoLogin(why),
            Said::Unread(why) => GhSaid::Unread { why },
        }
    }
}

impl Hub {
    /// The login connecting it would hold, without the tokens `gh` would take from its environment.
    pub(crate) async fn hub_gh_login(&self) -> Result<GhLogin, ApiError> {
        self.gh_login(GhTokens::TakenOut).await
    }

    async fn gh_login(&self, tokens: GhTokens) -> Result<GhLogin, ApiError> {
        let GhAsked { username, said } = self.ask_gh(false, tokens).await?;
        let Some(username) = username else {
            let installed = !matches!(said, Said::NoLogin(NoGhLogin::NotInstalled));
            return Ok(if installed { GhLogin::LoggedOut } else { GhLogin::NotInstalled });
        };
        let works = match said {
            Said::Works { .. } => GhLoginWorks::Yes,
            Said::NoLogin(NoGhLogin::Refused) => GhLoginWorks::Refused,
            Said::NoLogin(_) | Said::Unread(_) => GhLoginWorks::CouldntTell,
        };
        Ok(GhLogin::LoggedIn { username, works })
    }

    /// `gh` is who it is to an agent there, so a `GH_TOKEN` the profile exports is who it names. `None` when it
    /// couldn't be read, which the log says.
    pub(crate) async fn hub_machine_logins(&self) -> MachineLogins {
        let (gh, ssh) = tokio::join!(self.gh_login(GhTokens::AsAgentsHaveThem), self.ssh.read());
        let gh = gh
            .inspect_err(|e| {
                warn!(
                    name: "github.gh_unread",
                    error = e.message,
                    "Couldn't read gh's login on this machine"
                );
            })
            .ok();
        MachineLogins { gh, ssh }
    }

    pub(crate) async fn verified_gh_login(&self) -> Result<(TokenOwner, GithubToken), ApiError> {
        match self.ask_gh(true, GhTokens::TakenOut).await?.said {
            Said::Works { owner: Some(owner), token, .. } => Ok((owner, token)),
            // Never, since a fresh ask always asks GitHub.
            Said::Works { owner: None, .. } => {
                Err(ApiError::new(ErrorCode::Unavailable, "the hub couldn't ask GitHub whose gh's token is"))
            }
            Said::NoLogin(why @ NoGhLogin::Refused) => Err(ApiError::new(ErrorCode::InvalidRequest, refused(why))),
            Said::NoLogin(why) => Err(ApiError::new(ErrorCode::Conflict, refused(why))),
            Said::Unread(why) => Err(ApiError::new(ErrorCode::Unavailable, why)),
        }
    }

    pub(crate) async fn github_account_connect_gh(
        &self,
        owner: TokenOwner,
        token: GithubToken,
    ) -> Result<GithubAccount, ApiError> {
        let (logins, told, connected_at_ms) = (Arc::clone(&self.github_logins), owner.clone(), self.now_ms());
        let change = off_thread(move || logins.connect_gh(&told, token, connected_at_ms)).await?;
        let change = self.github_user_connected(change, owner.user, Some(owner.profile), connected_at_ms).await;
        Ok(self.announce_github_account(change))
    }

    /// A read that fails is said in the log, since it leaves the last token for a few minutes.
    pub(in super::super) async fn read_gh(&self) {
        let said = match self.ask_gh(false, GhTokens::TakenOut).await {
            Ok(asked) => asked.said.said(),
            Err(e) => GhSaid::Unread { why: e.message },
        };
        if let GhSaid::Unread { why } = &said {
            warn!(
                name: "github.gh_unread",
                error = why,
                "Couldn't read gh's login on this machine, which an account uses"
            );
        }
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        if let Err(e) = off_thread(move || logins.gh_read(said, clock.now_ms())).await {
            warn!(name: "github.gh_unkept", error = e.message, "Couldn't keep what reading gh's login came to");
        }
    }

    /// GitHub is asked whose the token is unless it's the one read last and `fresh` isn't asked for, since a token is
    /// only ever one user's. Refused only when the hub couldn't run `gh` at all.
    async fn ask_gh(&self, fresh: bool, tokens: GhTokens) -> Result<GhAsked, ApiError> {
        let read = self.gh.read(tokens).await.map_err(|e| ApiError::new(ErrorCode::Unavailable, e.to_string()))?;
        let (username, token, renews) = match read {
            GhRead::LoggedIn { username, token: Some(token), renews } => (username, token, renews),
            GhRead::LoggedIn { username, token: None, .. } => {
                return Ok(GhAsked { username: Some(username), said: Said::NoLogin(NoGhLogin::NoToken) });
            }
            GhRead::LoggedOut => {
                return Ok(GhAsked { username: None, said: Said::NoLogin(NoGhLogin::LoggedOut) });
            }
            GhRead::NotInstalled => {
                return Ok(GhAsked { username: None, said: Said::NoLogin(NoGhLogin::NotInstalled) });
            }
        };
        let known = self.github_logins.gh_known(self.now_ms());
        if !fresh && let Some((user, known)) = known.filter(|(_, known)| *known == token) {
            return Ok(GhAsked { username: Some(username), said: Said::Works { user, token: known, owner: None } });
        }
        Ok(GhAsked { username: Some(username), said: self.whose(token, renews, tokens).await })
    }

    /// Who GitHub says `token`, `gh`'s, is. One GitHub refuses that `gh` renews by itself is renewed, as a run of `gh`
    /// the person made would, and asked about again.
    async fn whose(&self, token: GithubToken, renews: bool, tokens: GhTokens) -> Said {
        let mut asked = self.github.token_owner(&token).await;
        let mut token = token;
        if renews
            && asked.as_ref().is_err_and(|e| e.code == ErrorCode::InvalidRequest)
            && let Some(renewed) = self.gh.renewed(tokens).await
        {
            asked = self.github.token_owner(&renewed).await;
            token = renewed;
        }
        match asked {
            Ok(owner) => Said::Works { user: owner.user.clone(), token, owner: Some(owner) },
            Err(e) if e.code == ErrorCode::InvalidRequest => Said::NoLogin(NoGhLogin::Refused),
            Err(e) => Said::Unread(e.message),
        }
    }
}

/// Why connecting `gh`'s login was refused, as `why` says, and what to do about it, then try again. *Unconfirmed:* the
/// words.
fn refused(why: NoGhLogin) -> String {
    let to_do = match why {
        NoGhLogin::NotInstalled => "Install gh, run gh auth login",
        NoGhLogin::LoggedOut | NoGhLogin::NoToken | NoGhLogin::Refused => "Run gh auth login",
    };
    // Each reason starts with gh's name, or GitHub's, so it starts a sentence as it is.
    format!("{why}. {to_do}, then try again.")
}

//! The hub asks GitHub between finding which are due and keeping the answer, never under the logins' lock.

use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{GithubAccount, GithubAccountId, GithubAppId, GithubLoginKind};
use tracing::{error, info, warn};

use super::{GithubAccountChange, GithubLogin, GithubLogins, MintDue, ProfileDue, SignedIn};
use crate::error::internal;
use crate::login_files::{Locked, LoginFile, Stored};
use crate::store::later_ms;
use github::{GithubRefreshToken, Renewal};

/// GitHub's last 8 hours, so the check every minute tries sixty times before the token ends. Renewing earlier would
/// renew more often, and each renewal revokes the token a push under way may be using. *Unconfirmed.*
pub(crate) const RENEWED_WITH_LEFT: Duration = Duration::from_hours(1);

/// What renews its token, as its file held it then, tells once GitHub has answered whether the account holds that
/// sign-in still.
#[derive(Debug)]
pub(crate) struct Due {
    pub(crate) account: GithubAccountId,
    pub(crate) refresh: GithubRefreshToken,
}

#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// At most one an account.
    pub(crate) due: Vec<Due>,
    pub(crate) changed: Vec<GithubAccount>,
    /// At most one an account.
    pub(crate) minting: Vec<MintDue>,
    pub(crate) apps: Vec<GithubAppId>,
    pub(crate) profiles: Vec<ProfileDue>,
    pub(crate) gh: bool,
}

impl GithubLogins {
    /// Finds the sign-ins due to be renewed, and what else is due, as the hub does as it starts and every minute after.
    /// One that nothing can renew needs signing in again, so it blocks once it's the default. One that needs signing in
    /// again already isn't due, and nor is one whose file holds what this build can't renew, which blocks as it is.
    pub(crate) fn check(&self, now_ms: i64) -> Result<Checked, ApiError> {
        self.changing(now_ms, |files| {
            let renewed_before = later_ms(now_ms, RENEWED_WITH_LEFT);
            let mut checked = Checked::default();
            for (account, file) in self.store.held_github_logins_of(GithubLoginKind::SignIn)? {
                let due = account.held_login.is_some_and(|held| {
                    !held.needs_sign_in && held.ends_at_ms.is_some_and(|ends_at_ms| ends_at_ms < renewed_before)
                });
                if !due {
                    continue;
                }
                // The file may hold another kind's login, which no sign-in's file holds, one in a form only a newer
                // build reads, none, or one that can't be read. Each blocks as it is while its account is the default,
                // as `token_of` says.
                let Ok(Stored::Secret(GithubLogin::SignIn(signed_in))) = files.read(&file) else { continue };
                match signed_in.renews_with(now_ms) {
                    Some(refresh) => checked.due.push(Due { account: account.id, refresh: refresh.clone() }),
                    None => checked.changed.extend(self.store.github_login_needs_sign_in(&account.id)?),
                }
            }
            checked.minting = self.installations_due(files, now_ms)?;
            checked.apps = self.store.github_app_keys()?.into_iter().map(|(app, _)| app).collect();
            checked.profiles = self.profiles_due(files, &checked.due, now_ms)?;
            checked.gh = self.holds_gh()?;
            Ok(checked)
        })
    }

    /// Tokens GitHub gave that can't be kept need signing in again, since GitHub revoked those the file holds as it
    /// gave them. What came for an account disconnected, signed in again or renewed meanwhile is let go of, since its
    /// login isn't the one GitHub was asked about.
    pub(crate) fn renewed(
        &self,
        due: &Due,
        renewal: Renewal,
        renewed_at_ms: i64,
    ) -> Result<Option<GithubAccountChange>, ApiError> {
        self.changing(renewed_at_ms, |files| {
            let Some(file) = self.holding_still(files, due)? else {
                info!(
                    name: "github.renewal_let_go",
                    account = %due.account,
                    "Let go of what renewing a sign-in came to, as it holds another now"
                );
                return Ok(None);
            };
            let account = match renewal {
                Renewal::Renewed(granted) => {
                    self.keep_renewed(files, due, &file, SignedIn::given(granted, renewed_at_ms))?
                }
                Renewal::Refused(said) => {
                    warn!(
                        name: "github.renewal_refused",
                        account = %due.account,
                        said,
                        "GitHub refused what renews a sign-in's token"
                    );
                    self.store.github_login_needs_sign_in(&due.account)?
                }
            };
            Ok(account.map(|account| GithubAccountChange { account, changed: true, settings: None }))
        })
    }

    fn keep_renewed(
        &self,
        files: &Locked<'_, GithubLogin>,
        due: &Due,
        file: &LoginFile,
        renewed: SignedIn,
    ) -> Result<Option<GithubAccount>, ApiError> {
        let ends_at_ms = renewed.token_ends_at_ms;
        if let Err(e) = files.replace(file, &GithubLogin::SignIn(renewed)) {
            error!(
                name: "github.renewal_unkept",
                account = %due.account,
                error = %e,
                "Couldn't keep a sign-in's renewed tokens, so it needs signing in"
            );
            return Ok(self.store.github_login_needs_sign_in(&due.account)?);
        }
        Ok(self.store.renew_github_sign_in(&due.account, ends_at_ms)?)
    }

    fn holding_still(&self, files: &Locked<'_, GithubLogin>, due: &Due) -> Result<Option<LoginFile>, ApiError> {
        // An account disconnected since is gone, and holds nothing to renew.
        if self.store.github_account(&due.account)?.is_none() {
            return Ok(None);
        }
        let Some(file) = self.store.github_login_file(&due.account)? else { return Ok(None) };
        match files.read(&file) {
            Ok(Stored::Secret(GithubLogin::SignIn(held))) if held.refresh.as_ref() == Some(&due.refresh) => {
                Ok(Some(file))
            }
            Ok(Stored::Secret(_) | Stored::Newer | Stored::Nothing) => Ok(None),
            Err(e) => Err(internal(format!("couldn't read the login of the GitHub account {}: {e}", due.account))),
        }
    }
}

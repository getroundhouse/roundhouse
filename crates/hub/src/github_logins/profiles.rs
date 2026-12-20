//! The hub asks GitHub between finding which are due and keeping the answer, never under the logins' lock, and keeps
//! what it heard as observations, as `crate::hub::observations::GithubUsername` says.

use std::time::Duration;

use github::TokenOwner;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccount, GithubAccountId, GithubToken, GithubUserId, GithubUsername};
use tracing::warn;

use super::{Due, GithubLogin, GithubLogins};
use crate::hub::{GithubAppBot, GithubProfile, GithubUsername as Username};
use crate::login_files::{Locked, LoginFile, Stored};

/// How often each account's profile is read, so a change on GitHub reaches workers within a day, at a call a day for
/// each account. One the hub doesn't know is asked at the next check. *Unconfirmed.*
pub(crate) const PROFILE_READ_EVERY: Duration = Duration::from_hours(24);

/// An account whose profile is due to be read, with its record's user, to check an answer is the same user.
#[derive(Debug)]
pub(crate) struct ProfileDue {
    pub(crate) account: GithubAccountId,
    pub(crate) user: GithubUserId,
    pub(crate) from: ReadFrom,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadFrom {
    /// GitHub, with the token the account's login's file held as the check found it.
    Github(GithubToken),
    /// Nothing outside the hub, since the account is an app's installation, whose user is the app's bot.
    Bot(GithubUsername),
    /// GitHub, with no login, by the user's number, since the account's own login can't be asked with.
    Nobody,
}

/// An account's username and profile as GitHub said them at `at_ms`. An app's installation's bot has no profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) account: GithubAccountId,
    pub(crate) username: GithubUsername,
    pub(crate) profile: Option<github::GithubProfile>,
    pub(crate) at_ms: i64,
}

impl GithubLogins {
    /// One being renewed, among `renewing`, is left for the next check, since GitHub revokes the token its file holds
    /// now as it gives the next. One whose own login can't be asked with is asked of GitHub with no login, as far as
    /// [`NobodyAsks`](super::nobody::NobodyAsks) lets it, unless GitHub has said it has no such user since `now_ms`
    /// less [`PROFILE_READ_EVERY`].
    pub(super) fn profiles_due(
        &self,
        files: &Locked<'_, GithubLogin>,
        renewing: &[Due],
        now_ms: i64,
    ) -> Result<Vec<ProfileDue>, ApiError> {
        let every = i64::try_from(PROFILE_READ_EVERY.as_millis()).unwrap_or(i64::MAX);
        let read_by = now_ms.saturating_sub(every);
        let mut due = Vec::new();
        for (account, file) in self.store.github_accounts_and_files()? {
            if !self.read_due(&account, read_by) {
                continue;
            }
            let (id, user) = (account.id.clone(), account.user.id);
            if let Some(installation) = &account.installation {
                let bot = self.observations.value_of::<GithubAppBot>(&installation.app);
                if let Some(bot) = bot.filter(|bot| bot.id == user) {
                    due.push(ProfileDue { account: id, user, from: ReadFrom::Bot(bot.name) });
                    continue;
                }
            } else if renewing.iter().any(|renewing| renewing.account == account.id) {
                continue;
            } else if let Some(token) = self.token_to_read_with(files, &account, file, now_ms) {
                due.push(ProfileDue { account: id, user, from: ReadFrom::Github(token) });
                continue;
            }
            let mut nobody = self.nobody.lock();
            if !nobody.no_such_user_since(&id, read_by) && nobody.may_ask(now_ms) {
                due.push(ProfileDue { account: id, user, from: ReadFrom::Nobody });
            }
        }
        Ok(due)
    }

    /// The account's token to read its profile with, while the login works at `now_ms` by its record and GitHub hasn't
    /// refused it since it was connected. `None` for one whose file holds no token, one only a newer build reads, or
    /// one that can't be read.
    fn token_to_read_with(
        &self,
        files: &Locked<'_, GithubLogin>,
        account: &GithubAccount,
        file: Option<LoginFile>,
        now_ms: i64,
    ) -> Option<GithubToken> {
        let held = account.held_login.filter(|held| held.works_at(now_ms))?;
        let refused = self.refused.lock().get(&account.id).copied();
        if refused.is_some_and(|refused_at_ms| refused_at_ms >= held.connected_at_ms) {
            return None;
        }
        let Ok(Stored::Secret(login)) = files.read(&file?) else { return None };
        match login {
            GithubLogin::Gh { user } => self.gh_token(user, now_ms).ok(),
            login @ (GithubLogin::Token(_)
            | GithubLogin::SignIn(_)
            | GithubLogin::Installation(_)
            | GithubLogin::App(_)) => login.token().cloned(),
        }
    }

    /// What GitHub calls its user isn't known, or, for any but an app's installation, what its profile says, or the
    /// last read of either was at `read_by` or before.
    fn read_due(&self, account: &GithubAccount, read_by: i64) -> bool {
        let username = self.observations.read_at::<Username>(&account.id);
        let read = if account.installation.is_some() {
            username
        } else {
            username
                .zip(self.observations.read_at::<GithubProfile>(&account.id))
                .map(|(name, profile)| name.min(profile))
        };
        read.is_none_or(|at_ms| at_ms <= read_by)
    }

    /// GitHub naming another user than the account's is let go of. GitHub refusing the token is kept, so the next check
    /// asks with no login, and anything else is asked again at the next check.
    pub(crate) fn profile_read(
        &self,
        due: &ProfileDue,
        read: Result<TokenOwner, ApiError>,
        asked_at_ms: i64,
    ) -> Result<Option<Heard>, ApiError> {
        let same = self.store.github_account(&due.account)?.is_some_and(|account| account.user.id == due.user);
        if !same {
            return Ok(None);
        }
        match read {
            Ok(owner) if owner.user.id == due.user => Ok(Some(Heard {
                account: due.account.clone(),
                username: owner.user.name,
                profile: Some(owner.profile),
                at_ms: asked_at_ms,
            })),
            Ok(_) => {
                warn!(
                    name: "github.token_of_another",
                    account = %due.account,
                    "GitHub said an account's token is another user's"
                );
                Ok(None)
            }
            Err(e) if e.code == ErrorCode::InvalidRequest => {
                warn!(
                    name: "github.token_refused",
                    account = %due.account,
                    error = e.message,
                    "GitHub didn't take an account's token, asked who it is"
                );
                self.refused.lock().insert(due.account.clone(), asked_at_ms);
                Ok(None)
            }
            Err(e) => {
                warn!(
                    name: "github.profile_unasked",
                    account = %due.account,
                    error = e.message,
                    "Couldn't ask GitHub who an account is, so the next check will"
                );
                Ok(None)
            }
        }
    }

    /// The default's credential is made from what the hub heard.
    pub(crate) fn heard_of(&self, now_ms: i64) -> Result<(), ApiError> {
        self.changing(now_ms, |_| Ok(()))
    }
}

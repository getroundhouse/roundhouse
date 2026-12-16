//! The hub default and the accounts projects select are resolved together, under the logins' lock.
//! `docs/decisions/git-credential-set-by-hub.md` says why the hub sets it, and `docs/principles/outside-systems.md`
//! why a default that can't be used blocks.

use std::collections::HashMap;

use protocol::client::ApiError;
use protocol::model::{
    GithubAccount, GithubAccountId, GithubInstallation, GithubLoginKind, GithubToken, GithubUser, HubSettings,
    InstalledApp, ProjectId, SentCredential, UnusableLogin,
};
use protocol::worker::{GitCredential, GitIdentity};
use tokio::sync::watch;
use tracing::{error, info};

use super::blocks::{Unusable, lost, no_account, reason, unnamed};
use super::{DefaultCredential, GithubLogin, GithubLogins};
use crate::hub::{GithubProfile, GithubUsername as Username};
use crate::login_files::{Locked, Stored};
use crate::store::StoreError;

/// The username git gives with an installation's token, as GitHub's docs say.
const INSTALLATION_USERNAME: &str = "x-access-token";

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ProjectCredentials {
    default: DefaultCredential,
    overrides: HashMap<ProjectId, DefaultCredential>,
}

impl ProjectCredentials {
    pub(crate) fn new(default: DefaultCredential) -> Self {
        Self { default, overrides: HashMap::new() }
    }

    pub(crate) fn for_project(&self, project: &ProjectId) -> &DefaultCredential {
        self.overrides.get(project).unwrap_or(&self.default)
    }
}

impl GithubLogins {
    pub(crate) fn project_credentials(&self) -> watch::Receiver<ProjectCredentials> {
        self.projects.subscribe()
    }

    /// It changes under the logins' lock, in the order the changes were made. Each worker's link follows it on its
    /// own task, so no change to the logins waits on a worker. *Unconfirmed:* a `watch`.
    pub(crate) fn git_credential(&self) -> watch::Receiver<DefaultCredential> {
        self.credential.subscribe()
    }

    /// Only the newest is kept, which is all a client takes. `None` until it's first recorded after this is called.
    pub(crate) fn recorded_settings(&self) -> watch::Receiver<Option<HubSettings>> {
        self.recorded.subscribe()
    }

    /// Works out what workers are sent whether `change` worked or not, since one that failed part way can have changed
    /// something.
    pub(super) fn changing<T>(
        &self,
        now_ms: i64,
        change: impl FnOnce(&Locked<'_, GithubLogin>) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let files = self.files.lock();
        let changed = change(&files);
        self.publish(&files, now_ms);
        changed
    }

    /// The default's first, then the others oldest first. One whose login can't be used now is left out, as GitHub
    /// would refuse it.
    pub(crate) fn readers(&self, now_ms: i64) -> Result<Vec<(GithubAccountId, GithubToken)>, ApiError> {
        let files = self.files.lock();
        let default = self.store.hub_settings()?.github.and_then(|github| github.account);
        let mut accounts = self.store.list_github_accounts()?;
        accounts.sort_by_key(|account| Some(&account.id) != default.as_ref());
        let mut readers = Vec::new();
        for account in accounts {
            if let Ok(token) = self.token_of(&files, &account, now_ms)? {
                readers.push((account.id, token));
            }
        }
        Ok(readers)
    }

    /// A write on behalf of a specific account must use its current login, even if another one could read.
    pub(crate) fn reader(&self, id: &GithubAccountId, now_ms: i64) -> Result<Option<GithubToken>, ApiError> {
        let files = self.files.lock();
        Ok(self.token_of(&files, &self.record(id)?, now_ms)?.ok())
    }

    /// An installation's record doesn't say when its token ends, so its file does.
    pub(super) fn token_of(
        &self,
        files: &Locked<'_, GithubLogin>,
        account: &GithubAccount,
        now_ms: i64,
    ) -> Result<Result<GithubToken, Unusable>, ApiError> {
        let Some(held) = account.held_login else { return Ok(Err(Unusable::Disconnected)) };
        if !held.works_at(now_ms) {
            let unusable = if held.needs_sign_in {
                Unusable::SignInAgain
            } else if held.how == GithubLoginKind::SignIn {
                self.ended_sign_in(files, account, now_ms)?
            } else {
                Unusable::Ended
            };
            return Ok(Err(unusable));
        }
        let Some(file) = self.store.github_login_file(&account.id)? else { return Ok(Err(Unusable::Disconnected)) };
        Ok(match files.read(&file) {
            Ok(Stored::Secret(GithubLogin::Installation(made))) if made.token_ends_at_ms <= now_ms => {
                Err(Unusable::Renewing)
            }
            Ok(Stored::Secret(GithubLogin::Gh { user })) => self.gh_token(user, now_ms),
            Ok(Stored::Secret(login)) => login.token().cloned().ok_or(Unusable::Unreadable(None)),
            Ok(Stored::Newer) => Err(Unusable::Newer),
            Ok(Stored::Nothing) => Err(Unusable::Unreadable(None)),
            Err(e) => Err(Unusable::Unreadable(Some(e))),
        })
    }

    /// Being renewed while what renews it still can, and otherwise only signing in again gives it a login that works.
    fn ended_sign_in(
        &self,
        files: &Locked<'_, GithubLogin>,
        account: &GithubAccount,
        now_ms: i64,
    ) -> Result<Unusable, ApiError> {
        let Some(file) = self.store.github_login_file(&account.id)? else { return Ok(Unusable::Disconnected) };
        let renewable = matches!(
            files.read(&file),
            Ok(Stored::Secret(GithubLogin::SignIn(signed_in))) if signed_in.renews_with(now_ms).is_some()
        );
        Ok(if renewable { Unusable::Renewing } else { Unusable::SignInAgain })
    }

    pub(super) fn publish(&self, files: &Locked<'_, GithubLogin>, now_ms: i64) {
        let credential = self.worked_out(files, now_ms);
        if let Some(sent) = credential.recorded() {
            self.record_sent(&sent);
        }
        let projects = match self.store.project_accounts() {
            Ok(accounts) => {
                let mut resolved = HashMap::new();
                let overrides = accounts
                    .into_iter()
                    .map(|(project, id)| {
                        let login = resolved.entry(id).or_insert_with_key(|id| self.credential_of(files, now_ms, id));
                        (project, login.clone())
                    })
                    .collect();
                ProjectCredentials { default: credential.clone(), overrides }
            }
            Err(e) => {
                error!(name: "github.projects_unread", error = %e, "Couldn’t read project GitHub accounts");
                ProjectCredentials::new(DefaultCredential::Blocked {
                    account: None,
                    why: UnusableLogin::Unreadable,
                    reason: "Roundhouse couldn’t read project GitHub accounts. It will try again.".into(),
                })
            }
        };
        self.projects.send_if_modified(|current| {
            if *current == projects {
                return false;
            }
            *current = projects;
            true
        });
        self.credential.send_if_modified(|current| {
            if *current == credential {
                return false;
            }
            // As the hub starts, too, so its log says what workers are sent from then. Of an account, only its ID.
            info!(
                name: "github.credential.changed",
                sent = ?credential.recorded(),
                "The hub’s default GitHub credential changed"
            );
            *current = credential;
            true
        });
        self.publish_workers(files, now_ms);
    }

    /// One that can't be recorded leaves the last record until the next change or check. Workers are sent it all the
    /// same.
    fn record_sent(&self, sent: &SentCredential) {
        match self.store.record_github_sent(sent) {
            Ok(Some(settings)) => {
                self.recorded.send_replace(Some(settings));
            }
            Ok(None) => {}
            Err(e) => {
                error!(
                    name: "github.sent_unrecorded",
                    error = %e,
                    "Couldn't record what workers are sent for github.com on the hub's settings"
                );
            }
        }
    }

    /// Never the machine's login in place of a block. So is a default the hub can't read, and an installation whose
    /// app's record it can't read. *Unconfirmed:* blocking for what the hub can't read. A default whose username the
    /// hub doesn't know yet is [`DefaultCredential::Unnamed`] until the hub has asked GitHub, which it does as it
    /// starts.
    fn worked_out(&self, files: &Locked<'_, GithubLogin>, now_ms: i64) -> DefaultCredential {
        let unread = |e: &dyn std::fmt::Display| {
            reason(
                &format!("Roundhouse couldn't read its default GitHub account ({e})"),
                "it can",
                "It tries again within a minute.",
            )
        };
        let default = match self.store.hub_settings() {
            Ok(settings) => settings.github.and_then(|github| github.account),
            Err(e) => {
                return DefaultCredential::Blocked {
                    reason: unread(&e),
                    account: None,
                    why: UnusableLogin::Unreadable,
                };
            }
        };
        let Some(id) = default else {
            let has_accounts = self.store.has_github_accounts().unwrap_or(false);
            return DefaultCredential::NoAccount { reason: no_account(has_accounts) };
        };
        self.credential_of(files, now_ms, &id)
    }

    pub(super) fn credential_of(
        &self,
        files: &Locked<'_, GithubLogin>,
        now_ms: i64,
        id: &GithubAccountId,
    ) -> DefaultCredential {
        let unread = |e: &dyn std::fmt::Display| {
            reason(
                &format!("Roundhouse couldn't read the GitHub account ({e})"),
                "it can",
                "It tries again within a minute.",
            )
        };
        let blocked = |why, reason| DefaultCredential::Blocked { reason, account: Some(id.clone()), why };
        let account = match self.store.github_account(id) {
            Ok(Some(account)) => account,
            Ok(None) => {
                let why = "Roundhouse no longer has this GitHub account";
                return blocked(
                    UnusableLogin::Unreadable,
                    reason(why, "another is chosen", "Choose another account in Settings."),
                );
            }
            Err(e) => return blocked(UnusableLogin::Unreadable, unread(&e)),
        };
        let token = match self.token_of(files, &account, now_ms) {
            Ok(Ok(token)) => token,
            Ok(Err(unusable)) => {
                // Named as the hub last heard GitHub call its user, for what the block says.
                let on = account.installation.as_ref().map(|installation| self.installed_on(&account, installation));
                return blocked(unusable.said(), lost(&self.named(&account), on.as_ref(), &unusable));
            }
            Err(e) => return blocked(UnusableLogin::Unreadable, unread(&e.message)),
        };
        let Some(username) = self.observations.value_of::<Username>(&account.id) else {
            return DefaultCredential::Unnamed { account: account.id, reason: unnamed() };
        };
        let user = GithubUser { id: account.user.id, name: username };
        if let Some(installation) = &account.installation {
            return match self.installed_app(&account, installation) {
                Ok(Some(installed)) => installation_credential(account.id, user, installed, token),
                // Removing an app forgets its installations' logins first, so only a store changed behind the hub's
                // back has one whose login can be used without the app.
                Ok(None) => {
                    let why = format!(
                        "Roundhouse has no record of the app the GitHub account, {}, is an installation of",
                        user.name,
                    );
                    blocked(UnusableLogin::Unreadable, reason(&why, "another is chosen", "Choose another default."))
                }
                Err(e) => blocked(UnusableLogin::Unreadable, unread(&e)),
            };
        }
        // One not known yet, as before the hub has first asked GitHub since it last started with none, commits as the
        // address GitHub gives the user, as for an account whose profile says no name or email, until it's read.
        let profile = self.observations.value_of::<GithubProfile>(&account.id).unwrap_or_default();
        let identity = Some(identity_of(&user, profile));
        let credential = GitCredential { username: user.name.clone(), token, identity };
        DefaultCredential::Account { account: account.id, credential, username: user.name, installation: None }
    }

    /// Named by their numbers while the hub hasn't heard GitHub's names, since they're only words a person reads.
    fn installed_app(
        &self,
        account: &GithubAccount,
        installation: &GithubInstallation,
    ) -> Result<Option<InstalledApp>, StoreError> {
        if self.store.github_app(installation.app)?.is_none() {
            return Ok(None);
        }
        Ok(Some(InstalledApp { slug: self.slug_of(installation.app), on: self.installed_on(account, installation) }))
    }
}

/// `x-access-token` as its username, as GitHub's docs give, and the bot as the commit identity, so commits, pushes and
/// pull requests all say the bot. A bot has no profile, so it's its name and the address GitHub links to it.
fn installation_credential(
    account: GithubAccountId,
    bot: GithubUser,
    installed: InstalledApp,
    token: GithubToken,
) -> DefaultCredential {
    let identity = identity_of(&bot, github::GithubProfile::default());
    let credential = GitCredential { username: INSTALLATION_USERNAME.into(), token, identity: Some(identity) };
    DefaultCredential::Account { account, credential, username: bot.name, installation: Some(installed) }
}

/// The name it goes by, or its username where git won't commit as that, and the email it shows everyone, or else
/// `<number>+<username>@users.noreply.github.com`, which GitHub links to the user whatever it's named later. Never the
/// primary email a sign-in can read, since GitHub refuses a push of commits by one the person keeps private.
fn identity_of(user: &GithubUser, profile: github::GithubProfile) -> GitIdentity {
    let GithubUser { id, name: username } = user;
    GitIdentity {
        name: profile.name.filter(|name| git_commits_as(name)).unwrap_or_else(|| username.to_string()),
        email: profile.email.unwrap_or_else(|| format!("{id}+{username}@users.noreply.github.com")),
    }
}

/// Git takes `<`, `>` and line ends out of a name, trims crud from both ends, and refuses a name with nothing left.
/// Crud is each byte up to a space, and `.`, `,`, `:`, `;`, `<`, `>`, `"`, `\` and `'`, as of git 2.31, the oldest the
/// worker uses. Later gits keep `.`, so a name of only dots is the username on every git.
fn git_commits_as(name: &str) -> bool {
    name.chars().any(|c| c > ' ' && !".,:;<>\"\\'".contains(c))
}

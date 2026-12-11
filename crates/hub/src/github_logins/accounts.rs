use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use github::TokenOwner;
use parking_lot::Mutex;
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    GithubAccount, GithubAccountId, GithubAppId, GithubAppSlug, GithubInstallation, GithubLoginKind, GithubToken,
    GithubUser, GithubUserId, GithubUsername, HubSettings, UnusableLogin,
};
use tokio::sync::watch;

use super::blocks::Unusable;
use super::gh_login::GhKept;
use super::nobody::NobodyAsks;
use super::{DefaultCredential, GithubLogin};
use crate::error::internal;
use crate::hub::{GithubAppSaid as AppSaid, GithubUsername as Username, InstalledOn, Observations};
use crate::login_files::{Locked, LoginFiles, SecretsInMemory};
use crate::pasted_token::pasted_token;
use crate::store::{GithubConnected, GithubConnecting, GithubRemoved, Store, StoreError};

/// One at a time, under their files' lock, so none finds another half done. Synchronous, and only called off the async
/// threads. Nothing here calls GitHub, which is asked before the lock is taken, a worker, or a client.
pub(crate) struct GithubLogins {
    pub(super) store: Arc<Store>,
    /// Holds what GitHub calls each account's user and what its profile says, as
    /// `crate::hub::observations::GithubUsername` says.
    pub(super) observations: Arc<Observations>,
    pub(super) files: LoginFiles<GithubLogin>,
    /// The default's credential as of the last change, which is made under the lock.
    pub(super) credential: watch::Sender<DefaultCredential>,
    /// The settings as of the last time what workers are sent was recorded on them, under the lock.
    pub(super) recorded: watch::Sender<Option<HubSettings>>,
    /// Only in memory, as `GithubLogins::gh_read` says.
    pub(super) gh: Mutex<Option<GhKept>>,
    /// Only in memory, so the account is asked about with no login from then until it's connected again.
    pub(super) refused: Mutex<HashMap<GithubAccountId, i64>>,
    pub(super) nobody: Mutex<NobodyAsks>,
}

pub(crate) struct Connect {
    pub(super) token: GithubToken,
    /// The account whose login it renews, or `None` for a new one, or the one already holding the token.
    pub(super) id: Option<GithubAccountId>,
    pub(super) new_id: GithubAccountId,
    pub(super) connected_at_ms: i64,
}

impl Connect {
    /// Refused as [`pasted_token`] says.
    pub(crate) fn new(asked: GithubAccountConnect, connected_at_ms: i64) -> Result<Self, ApiError> {
        let GithubAccountConnect { token, id } = asked;
        let token = GithubToken::new(pasted_token(token.as_str())?);
        let new_id = GithubAccountId::from(uuid::Uuid::new_v4().to_string());
        Ok(Self { token, id, new_id, connected_at_ms })
    }

    pub(crate) fn token(&self) -> &GithubToken {
        &self.token
    }

    /// By the hub's clock, which is when GitHub was asked whose it is.
    pub(crate) fn connected_at_ms(&self) -> i64 {
        self.connected_at_ms
    }
}

/// An account after a change to it, with the settings when it changed the default, so the hub announces only what did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GithubAccountChange {
    pub(crate) account: GithubAccount,
    pub(crate) changed: bool,
    pub(crate) settings: Option<HubSettings>,
}

impl GithubAccountChange {
    pub(super) fn unchanged(account: GithubAccount) -> Self {
        Self { account, changed: false, settings: None }
    }

    /// Rereads the settings once what workers are sent is recorded on them too, so the copy the hub announces never
    /// names a default with what's sent for the one before it.
    pub(crate) fn settled(self, store: &Store) -> Result<Self, ApiError> {
        let settings = self.settings.map(|_| store.hub_settings()).transpose()?;
        Ok(Self { settings, ..self })
    }
}

/// An app's installation's record is kept with no login, and any other account is removed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Disconnected {
    Kept(GithubAccountChange),
    Removed(GithubRemoved),
}

enum KeptFor {
    Account(GithubAccountId),
    App(GithubAppId),
}

impl fmt::Display for KeptFor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeptFor::Account(id) => id.fmt(f),
            KeptFor::App(id) => write!(f, "the app {id}"),
        }
    }
}

enum Plan {
    /// An account holds it already, as when a client sends the same again, so nothing changes.
    Held(GithubAccount),
    /// Kept as the login of this account, made if it's new.
    Keep(GithubAccountId),
}

impl GithubLogins {
    /// Recorded on the hub's settings before any client can read them.
    pub(crate) fn new(store: Arc<Store>, observations: Arc<Observations>, data_dir: &Path, now_ms: i64) -> Self {
        Self::with_files(store, observations, LoginFiles::new(data_dir), now_ms)
    }

    pub(crate) fn in_memory(
        store: Arc<Store>,
        observations: Arc<Observations>,
        now_ms: i64,
        secrets: SecretsInMemory,
    ) -> Self {
        Self::with_files(store, observations, LoginFiles::in_memory(secrets), now_ms)
    }

    fn with_files(
        store: Arc<Store>,
        observations: Arc<Observations>,
        files: LoginFiles<GithubLogin>,
        now_ms: i64,
    ) -> Self {
        // Replaced before this returns, so before anything can follow it. A block, so even a mistake there fails
        // closed.
        let reason = "Roundhouse hasn't read its GitHub accounts".to_string();
        let unread = DefaultCredential::Blocked { reason, account: None, why: UnusableLogin::Unreadable };
        let logins = Self {
            store,
            observations,
            files,
            credential: watch::Sender::new(unread),
            recorded: watch::Sender::new(None),
            gh: Mutex::new(None),
            refused: Mutex::new(HashMap::new()),
            nobody: Mutex::new(NobodyAsks::default()),
        };
        logins.publish(&logins.files.lock(), now_ms);
        logins
    }

    /// `None` when GitHub has to be asked whose it is. Refused as [`GithubLogins::connect`] would refuse it without
    /// knowing whose it is.
    pub(crate) fn held(&self, connect: &Connect) -> Result<Option<GithubAccountChange>, ApiError> {
        let files = self.files.lock();
        Ok(match self.plan(&files, connect, None)? {
            Plan::Held(account) => Some(GithubAccountChange::unchanged(account)),
            Plan::Keep(_) => None,
        })
    }

    /// What GitHub said is checked again under the lock, since another connect can have come between. The token is kept
    /// before the row is written, as [`Locked::connect`] says.
    pub(crate) fn connect(&self, connect: &Connect, owner: &TokenOwner) -> Result<GithubAccountChange, ApiError> {
        self.changing(connect.connected_at_ms, |files| {
            let id = match self.plan(files, connect, Some(&owner.user))? {
                Plan::Held(account) => return Ok(GithubAccountChange::unchanged(account)),
                Plan::Keep(id) => id,
            };
            let (account, settings) = files.connect(&GithubLogin::Token(connect.token.clone()), |file| {
                let connecting = GithubConnecting {
                    account: &id,
                    user: &owner.user,
                    how: GithubLoginKind::Token,
                    file,
                    connected_at_ms: connect.connected_at_ms,
                    ends_at_ms: owner.ends_at_ms,
                    installation: None,
                };
                let GithubConnected { account, replaced, settings } = self.store.connect_github_login(&connecting)?;
                Ok(((account, settings), replaced))
            })?;
            Ok(GithubAccountChange { account, changed: true, settings })
        })?
        .settled(&self.store)
    }

    /// The account goes too, unless it's an app's installation, whose record stays until its app is removed, so the hub
    /// doesn't connect it again by itself. The file goes first, as [`Locked::disconnect`] says.
    pub(crate) fn disconnect(&self, id: &GithubAccountId, now_ms: i64) -> Result<Disconnected, ApiError> {
        let disconnected = self.changing(now_ms, |files| {
            let account = self.record(id)?;
            let file = self.store.github_login_file(id)?;
            if account.installation.is_some() {
                if let Some(file) = file
                    && let Some(account) = files.disconnect(&file, || Ok(self.store.clear_github_login(id)?))?
                {
                    return Ok(Disconnected::Kept(GithubAccountChange { account, changed: true, settings: None }));
                }
                return Ok(Disconnected::Kept(GithubAccountChange::unchanged(account)));
            }
            let remove = || {
                let gone = || StoreError::NotFound { kind: "GitHub account", id: id.to_string() };
                Ok(self.store.remove_github_account(id)?.ok_or_else(gone)?)
            };
            let removed = match file {
                Some(file) => files.disconnect(&file, remove)?,
                None => remove()?,
            };
            if !self.holds_gh()? {
                *self.gh.lock() = None;
            }
            self.refused.lock().remove(id);
            Ok(Disconnected::Removed(removed))
        })?;
        match disconnected {
            Disconnected::Removed(GithubRemoved { account, rev, settings }) => {
                let settings = settings.map(|_| self.store.hub_settings()).transpose()?;
                Ok(Disconnected::Removed(GithubRemoved { account, rev, settings }))
            }
            kept @ Disconnected::Kept(_) => Ok(kept),
        }
    }

    /// Sets the default GitHub account, under the same lock that connects and disconnects, so the login it checks is
    /// still there as it's chosen. Answers with the settings as they are once what workers are sent for it is recorded
    /// too.
    pub(crate) fn set_default(&self, account: Option<&GithubAccountId>, now_ms: i64) -> Result<HubSettings, ApiError> {
        self.changing(now_ms, |files| {
            if let Some(id) = account {
                self.usable(files, id, now_ms)?;
            }
            self.store.set_github_default(account)?;
            Ok(())
        })?;
        Ok(self.store.hub_settings()?)
    }

    /// Tidies the accounts' and apps' files as the hub starts, as [`Locked::tidy`] says.
    pub(crate) fn tidy(&self, now_ms: i64) -> Result<(), ApiError> {
        self.changing(now_ms, |files| {
            let accounts = self.store.github_login_files()?.into_iter().map(|(id, file)| (KeptFor::Account(id), file));
            let apps = self.store.github_app_keys()?.into_iter().map(|(id, file)| (KeptFor::App(id), file));
            files.tidy(accounts.chain(apps).collect(), |kept_for| match kept_for {
                // As disconnecting it would have, had the hub not stopped between letting go of its file and its row.
                KeptFor::Account(id) => {
                    let installation =
                        self.store.github_account(id)?.is_some_and(|account| account.installation.is_some());
                    if installation {
                        self.store.clear_github_login(id)?;
                    } else {
                        self.store.remove_github_account(id)?;
                    }
                    Ok(())
                }
                // As removing it would have, had the hub not stopped between letting go of its key and its record.
                KeptFor::App(id) => {
                    self.store.remove_github_app(*id)?;
                    Ok(())
                }
            })
        })
    }

    /// A token another account holds is refused under `connect.id`, and so, once GitHub has said, is a token of another
    /// user than `connect.id`'s.
    fn plan(
        &self,
        files: &Locked<'_, GithubLogin>,
        connect: &Connect,
        user: Option<&GithubUser>,
    ) -> Result<Plan, ApiError> {
        let token = GithubLogin::Token(connect.token.clone());
        if let Some(holding) = files.holding(self.store.held_github_logins()?, &token) {
            return match &connect.id {
                Some(id) if *id != holding => Err(ApiError::new(
                    ErrorCode::Conflict,
                    format!("the GitHub account {holding} holds that token already"),
                )),
                _ => Ok(Plan::Held(self.record(&holding)?)),
            };
        }
        let Some(id) = &connect.id else { return Ok(Plan::Keep(connect.new_id.clone())) };
        let account = self.record(id)?;
        match user {
            Some(user) if user.id != account.user.id => {
                let message = format!("that token is {}'s on GitHub, not {}'s", user.name, self.named(&account));
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            _ => Ok(Plan::Keep(id.clone())),
        }
    }

    /// Refused with `Conflict`: disconnected, ended, needing signing in again, being renewed, in a form only a newer
    /// build reads, or with no file that holds a token.
    fn usable(&self, files: &Locked<'_, GithubLogin>, id: &GithubAccountId, now_ms: i64) -> Result<(), ApiError> {
        let account = self.record(id)?;
        let name = self.named(&account);
        match self.token_of(files, &account, now_ms)? {
            Ok(_) => Ok(()),
            Err(Unusable::Unreadable(Some(e))) => Err(internal(format!("couldn't read {name}'s login: {e}"))),
            Err(Unusable::Disconnected | Unusable::Ended | Unusable::Unreadable(None)) => {
                let message = format!("{name} needs a login; renew or reconnect it first");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::SignInAgain) => {
                let message = format!("{name} needs signing in with GitHub again first");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::Renewing) => {
                let renewing = if account.installation.is_some() { "token" } else { "sign-in with GitHub" };
                let message = format!("{name}'s {renewing} is being renewed; try again in a minute");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::Newer) => {
                let message = format!("{name}'s login is one only a newer Roundhouse can read");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhLoggedOut(why)) => {
                let message = format!("gh on the hub's machine has no login that works for {name} ({why})");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhOtherUser(now)) => {
                let message = format!("gh on the hub's machine is logged in as {now} now, not {name}");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhUnread(_)) => {
                let message = format!("the hub couldn't read gh's login for {name} lately; try again in a minute");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
        }
    }

    pub(super) fn record(&self, id: &GithubAccountId) -> Result<GithubAccount, ApiError> {
        let found = self.store.github_account(id)?;
        Ok(found.ok_or_else(|| StoreError::NotFound { kind: "GitHub account", id: id.to_string() })?)
    }

    /// Its name, or its number, as `#<number>`, while that isn't known, for what the logins say of it to a person.
    pub(super) fn named(&self, account: &GithubAccount) -> GithubUsername {
        self.observations.value_of::<Username>(&account.id).unwrap_or_else(|| by_number(account.user.id))
    }

    /// The name of the user or organization it's on, or its number while that isn't known.
    pub(super) fn installed_on(&self, account: &GithubAccount, installation: &GithubInstallation) -> GithubUsername {
        self.observations.value_of::<InstalledOn>(&account.id).unwrap_or_else(|| by_number(installation.on.id))
    }

    /// Its slug, or its number while that isn't known.
    pub(super) fn slug_of(&self, app: GithubAppId) -> GithubAppSlug {
        let said = self.observations.value_of::<AppSaid>(&app);
        said.map_or_else(|| GithubAppSlug::from(format!("#{app}").as_str()), |said| said.slug)
    }
}

fn by_number(id: GithubUserId) -> GithubUsername {
    GithubUsername::from(format!("#{id}").as_str())
}

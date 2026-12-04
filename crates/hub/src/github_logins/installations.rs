//! The hub asks GitHub between these, never under the logins' lock.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::{
    GithubAccount, GithubAccountId, GithubAppId, GithubInstallation, GithubInstallationId, GithubLoginKind, GithubUser,
    GithubUserId,
};
use tracing::{info, warn};

use super::{GithubAccountChange, GithubLogin, GithubLogins, InstallationToken};
use crate::hub::GithubAppSaid;
use crate::login_files::{Locked, LoginFile, Stored};
use crate::store::{GithubConnected, GithubConnecting, later_ms};
use github::{GithubAppKey, Installation, Minted};

/// How much an installation's token has left when the hub makes the next token. GitHub's tokens last an hour, so the
/// next is made about every 40 minutes, and the check every minute tries twenty times before the token ends. Making
/// one takes nothing from the last token, so making it early costs only a call. *Unconfirmed.*
pub(crate) const MINTED_WITH_LEFT: Duration = Duration::from_mins(20);

#[derive(Debug)]
pub(crate) struct MintDue {
    pub(crate) account: GithubAccountId,
    pub(crate) app: GithubAppId,
    pub(crate) installation: GithubInstallationId,
    pub(crate) key: GithubAppKey,
}

#[derive(Debug, Default)]
pub(crate) struct Looked {
    pub(crate) connect: Vec<Installation>,
    pub(crate) forgot: Vec<GithubAccount>,
}

pub(crate) struct InstallationLogins {
    app: GithubAppId,
    files: HashSet<LoginFile>,
}

impl GithubLogins {
    /// A connection made while the list is in flight has a new file, so a reply from before GitHub listed that
    /// installation leaves the new login alone.
    pub(crate) fn installation_logins(&self, app: GithubAppId) -> Result<InstallationLogins, ApiError> {
        let files = self.store.installation_accounts(app)?.into_iter().filter_map(|(_, file)| file).collect();
        Ok(InstallationLogins { app, files })
    }

    /// A missing installation's login is forgotten only if it's still the same login as `before` the look. An app
    /// that's gone or whose owner the hub doesn't know has nothing connected or forgotten.
    pub(crate) fn installations_found(
        &self,
        before: &InstallationLogins,
        found: &[Installation],
        by_person: bool,
        now_ms: i64,
    ) -> Result<Looked, ApiError> {
        let app = before.app;
        self.changing(now_ms, |files| {
            let Some(owner) = self.owner_of(app)? else { return Ok(Looked::default()) };
            let found: Vec<&Installation> =
                found.iter().filter(|installation| on_its_owner(owner, installation)).collect();
            let accounts = self.store.installation_accounts(app)?;
            let mut looked = Looked::default();
            for (account, file) in &accounts {
                let listed = |id| found.iter().any(|installation| installation.id == id);
                let (Some(installation), Some(file)) = (&account.installation, file) else { continue };
                if before.files.contains(file) && !listed(installation.id) {
                    info!(
                        name: "github.installation_forgotten",
                        account = %account.id,
                        "Forgot an installation's login, as GitHub no longer lists it"
                    );
                    looked.forgot.extend(files.disconnect(file, || Ok(self.store.clear_github_login(&account.id)?))?);
                }
            }
            let on = |installation: &Installation| {
                accounts.iter().map(|(account, _)| account).find(|account| {
                    account.installation.as_ref().is_some_and(|installed| installed.on.id == installation.on.id)
                })
            };
            looked.connect = found
                .into_iter()
                .filter(|installation| wanted(on(installation), installation, by_person))
                .cloned()
                .collect();
            Ok(looked)
        })
    }

    /// Connects the installation only while it's still [`wanted`], [`on_its_owner`], and the app is still kept, and its
    /// owner is known. The first account the hub has a record of becomes the default, as it does however it's
    /// connected.
    pub(crate) fn connect_installation(
        &self,
        app: GithubAppId,
        bot: &GithubUser,
        installation: &Installation,
        token: InstallationToken,
        by_person: bool,
        now_ms: i64,
    ) -> Result<Option<GithubAccountChange>, ApiError> {
        self.changing(now_ms, |files| {
            let Some(owner) = self.owner_of(app)? else { return Ok(None) };
            let account = self.store.installed_on(app, installation.on.id)?;
            if !on_its_owner(owner, installation) || !wanted(account.as_ref(), installation, by_person) {
                return Ok(None);
            }
            let new_id = GithubAccountId::from(uuid::Uuid::new_v4().to_string());
            let installed = GithubInstallation { app, id: installation.id, on: installation.on.number() };
            let (account, settings) = files.connect(&GithubLogin::Installation(token), |file| {
                let how = GithubLoginKind::App;
                let connecting = GithubConnecting {
                    account: &new_id,
                    user: bot,
                    how,
                    file,
                    connected_at_ms: now_ms,
                    ends_at_ms: None,
                    installation: None,
                };
                let GithubConnected { account, replaced, settings } =
                    self.store.connect_github_installation(&connecting, &installed)?;
                Ok(((account, settings), replaced))
            })?;
            Ok(Some(GithubAccountChange { account, changed: true, settings }))
        })?
        .map(|change| change.settled(&self.store))
        .transpose()
    }

    /// `None` for one that's gone, and while what GitHub says of it isn't known, which is never taken for an owner.
    fn owner_of(&self, app: GithubAppId) -> Result<Option<GithubUserId>, ApiError> {
        if self.store.github_app(app)?.is_none() {
            return Ok(None);
        }
        Ok(self.observations.value_of::<GithubAppSaid>(&app).map(|said| said.owner.id))
    }

    /// One whose app's key can't be read is said and left, so it blocks once its token ends, saying it's being renewed.
    /// *Unconfirmed:* every installation's token, not only the default account's.
    pub(super) fn installations_due(
        &self,
        files: &Locked<'_, GithubLogin>,
        now_ms: i64,
    ) -> Result<Vec<MintDue>, ApiError> {
        let minted_before = later_ms(now_ms, MINTED_WITH_LEFT);
        let mut keys: HashMap<GithubAppId, Option<GithubAppKey>> = HashMap::new();
        let mut due = Vec::new();
        for (account, file) in self.store.held_github_installations()? {
            let Some(installation) = account.installation else { continue };
            let Ok(Stored::Secret(GithubLogin::Installation(held))) = files.read(&file) else { continue };
            if held.token_ends_at_ms >= minted_before {
                continue;
            }
            let key = keys.entry(installation.app).or_insert_with(|| {
                self.app_key_in(files, installation.app)
                    .inspect_err(|e| {
                        warn!(
                            name: "github.installation_tokens_unmade",
                            app = %installation.app,
                            error = e.message,
                            "Couldn't make installations' tokens"
                        );
                    })
                    .ok()
                    .map(|(_, key)| key)
            });
            if let Some(key) = key {
                let (app, installation) = (installation.app, installation.id);
                due.push(MintDue { account: account.id, app, installation, key: key.clone() });
            }
        }
        Ok(due)
    }

    /// When GitHub has no such installation any more, its login is forgotten, as disconnecting it would. A token that
    /// can't be kept is said, and left for the next check, since the last works until it ends.
    pub(crate) fn minted(
        &self,
        due: &MintDue,
        minted: Minted,
        minted_at_ms: i64,
    ) -> Result<Option<GithubAccountChange>, ApiError> {
        self.changing(minted_at_ms, |files| {
            let Some(account) = self.store.github_account(&due.account)? else { return Ok(None) };
            let installed = account.installation.is_some_and(|installation| installation.id == due.installation);
            let Some(file) = self.store.github_login_file(&due.account)?.filter(|_| installed) else { return Ok(None) };
            match minted {
                Minted::Token { token, ends_at_ms } => {
                    let made = GithubLogin::Installation(InstallationToken { token, token_ends_at_ms: ends_at_ms });
                    if let Err(e) = files.replace(&file, &made) {
                        warn!(
                            name: "github.installation_token_unkept",
                            account = %due.account,
                            error = %e,
                            "Couldn't keep an installation's new token, so the next check makes another"
                        );
                    }
                    Ok(None)
                }
                Minted::Gone => {
                    info!(
                        name: "github.installation_gone",
                        account = %due.account,
                        "Forgot an installation's login, as GitHub has no such installation"
                    );
                    let forgot = files.disconnect(&file, || Ok(self.store.clear_github_login(&due.account)?))?;
                    Ok(forgot.map(|account| GithubAccountChange { account, changed: true, settings: None }))
                }
            }
        })
    }
}

/// One with none, or with another installation, as when the app was installed there again, is connected, and one that
/// was disconnected only when the person asks, since disconnecting it was theirs. *Unconfirmed:* the checks leaving one
/// the person disconnected, and one installed again connecting in place.
fn wanted(account: Option<&GithubAccount>, installation: &Installation, by_person: bool) -> bool {
    let Some(account) = account else { return true };
    if account.installation.as_ref().is_none_or(|installed| installed.id != installation.id) {
        return true;
    }
    account.held_login.is_none() && by_person
}

/// A GitHub App is private, so only its owner can install it. One elsewhere, as once the person has made the app
/// public, is someone else's, which the hub doesn't connect, so no one but the owner has agents act as the app.
/// *Unconfirmed:* leaving out one elsewhere rather than connecting it.
fn on_its_owner(owner: GithubUserId, installation: &Installation) -> bool {
    installation.on.id == owner
}

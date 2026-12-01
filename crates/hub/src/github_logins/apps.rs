use protocol::client::github_apps::GithubManifestCode;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccount, GithubApp, GithubAppId, Rev};

use super::{GithubLogin, GithubLogins};
use crate::error::internal;
use crate::login_files::{Locked, Stored};
use crate::store::{GithubAppMaking, StoreError};
use github::{GithubAppKey, MadeApp};

/// An app after a change to it, with whether it changed, so the hub announces only what did.
pub(crate) struct AppChange {
    pub(crate) app: GithubApp,
    pub(crate) changed: bool,
}

/// An app removed, with the record of each of its installations' accounts whose login that forgot.
pub(crate) struct AppRemoved {
    pub(crate) app: GithubApp,
    pub(crate) rev: Rev,
    pub(crate) accounts: Vec<GithubAccount>,
}

impl GithubLogins {
    /// Making it again is answered with it. *Unconfirmed:* keeping the code an app was made from.
    pub(crate) fn made_from(&self, code: &GithubManifestCode) -> Result<Option<GithubApp>, ApiError> {
        Ok(self.store.github_app_made_from(code)?)
    }

    /// Its key is kept before its record, as [`Locked::connect`] says, unless an app from that code, or of its number,
    /// is kept already. It changes no account's login, so what workers are sent stays as it is.
    pub(crate) fn keep_app(&self, made: &MadeApp, code: &GithubManifestCode) -> Result<AppChange, ApiError> {
        let files = self.files.lock();
        if let Some(app) = self.store.github_app_made_from(code)?.or(self.store.github_app(made.id)?) {
            return Ok(AppChange { app, changed: false });
        }
        let app = files.connect(&GithubLogin::App(made.key.clone()), |file| {
            let making = GithubAppMaking { id: made.id, key: file, made_from: code };
            Ok((self.store.make_github_app(&making)?, None))
        })?;
        Ok(AppChange { app, changed: true })
    }

    /// Refused with `NotFound` when the hub has no record of it, and with `Conflict` when its key is gone, or in a form
    /// only a newer build reads.
    pub(crate) fn app_key(&self, id: GithubAppId) -> Result<(GithubApp, GithubAppKey), ApiError> {
        self.app_key_in(&self.files.lock(), id)
    }

    pub(super) fn app_key_in(
        &self,
        files: &Locked<'_, GithubLogin>,
        id: GithubAppId,
    ) -> Result<(GithubApp, GithubAppKey), ApiError> {
        let (app, file) = self.store.github_app_key(id)?;
        let read = file.map_or(Ok(Stored::Nothing), |file| files.read(&file));
        // Named as the hub last heard GitHub call it, for what's said of it.
        let slug = self.slug_of(id);
        let refused = |why: &str| Err(ApiError::new(ErrorCode::Conflict, format!("{why} the key of {slug}")));
        match read {
            Ok(Stored::Secret(GithubLogin::App(key))) => Ok((app, key)),
            Ok(Stored::Newer) => refused("only a newer Roundhouse can read"),
            Ok(Stored::Secret(_) | Stored::Nothing) => refused("Roundhouse can't find"),
            Err(e) => Err(internal(format!("couldn't read the key of {slug}: {e}"))),
        }
    }

    /// Each installation's login goes first, then its key, then its record, so whatever stops the hub between leaves a
    /// record whose key is gone, which tidying removes, and never a token or a key that was to be forgotten. Refused
    /// with `NotFound` when the hub has no record of it.
    pub(crate) fn remove_app(&self, id: GithubAppId, now_ms: i64) -> Result<AppRemoved, ApiError> {
        self.changing(now_ms, |files| {
            let (app, key) = self.store.github_app_key(id)?;
            let mut accounts = Vec::new();
            for (account, file) in self.store.installation_accounts(id)? {
                let Some(file) = file else { continue };
                accounts.extend(files.disconnect(&file, || Ok(self.store.clear_github_login(&account.id)?))?);
            }
            let removed = match key {
                Some(key) => files.disconnect(&key, || Ok(self.store.remove_github_app(id)?))?,
                None => self.store.remove_github_app(id)?,
            };
            let rev = removed.ok_or_else(|| StoreError::NotFound { kind: "app of your own", id: id.to_string() })?;
            Ok(AppRemoved { app, rev, accounts })
        })
    }
}

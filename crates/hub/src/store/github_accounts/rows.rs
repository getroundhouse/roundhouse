use std::collections::HashSet;

use protocol::model::{
    GithubAccount, GithubAccountId, GithubAppId, GithubInstallation, GithubInstallationId, GithubLoginKind, GithubUser,
    GithubUserId, GithubUserNumber, HeldGithubLogin, HubSettings, Rev,
};
use rusqlite::{Connection, OptionalExtension as _, Row, Transaction, params};

use super::super::hub_settings::hub_settings;
use super::super::{
    ByColumn, Columns, OneValue, Store, StoreError, columns, current_rev, lock, rev_of, text_from, text_of,
};
use crate::browser_sessions::HubBrowser;
use crate::login_files::LoginFile;

columns! {
    pub(super) struct GithubAccountColumns {
        id, user_id, login_kind, login_file, login_connected_at_ms, login_ends_at_ms, rev,
        login_needs_sign_in, app_id, installation_id, installed_on_id,
    }
}

/// A login being connected to an account, which is made if the hub has no record of it.
#[derive(Clone, Copy)]
pub(crate) struct GithubConnecting<'a> {
    pub(crate) account: &'a GithubAccountId,
    pub(crate) user: &'a GithubUser,
    pub(crate) how: GithubLoginKind,
    pub(crate) file: &'a LoginFile,
    pub(crate) connected_at_ms: i64,
    pub(crate) ends_at_ms: Option<i64>,
    /// `None` for any login but an app's installation.
    pub(crate) installation: Option<&'a GithubInstallation>,
}

/// A GitHub account connected, with the file of the login it replaced, for the hub to let go of, and the settings when
/// connecting made it the default.
pub(crate) struct GithubConnected {
    pub(crate) account: GithubAccount,
    pub(crate) replaced: Option<LoginFile>,
    pub(crate) settings: Option<HubSettings>,
}

/// It holds a login only when the file is one the hub names and it says how and when it was connected. One that names
/// another file is cleared as the hub starts.
pub(super) fn account_at(row: &Row<'_>) -> rusqlite::Result<(GithubAccount, Option<LoginFile>)> {
    let c = GithubAccountColumns::at(0);
    let file = row.at::<Option<String>>(c.login_file)?.as_deref().and_then(LoginFile::parse);
    let held = match (file, row.at::<Option<String>>(c.login_kind)?, row.at::<Option<i64>>(c.login_connected_at_ms)?) {
        (Some(file), Some(how), Some(connected_at_ms)) => {
            let held = HeldGithubLogin {
                how: text_from(c.login_kind, how)?,
                connected_at_ms,
                ends_at_ms: row.at(c.login_ends_at_ms)?,
                needs_sign_in: row.at(c.login_needs_sign_in)?,
            };
            Some((file, held))
        }
        _ => None,
    };
    let account = GithubAccount {
        id: row.at::<String>(c.id)?.into(),
        user: GithubUserNumber { id: GithubUserId::new(row.at(c.user_id)?) },
        held_login: held.as_ref().map(|(_, held)| *held),
        installation: installation_at(row)?,
        rev: rev_of(row, c.rev)?,
    };
    Ok((account, held.map(|(file, _)| file)))
}

/// When all three of its columns say so. What GitHub calls the user or organization it's on is an observation, so it's
/// named by its number.
fn installation_at(row: &Row<'_>) -> rusqlite::Result<Option<GithubInstallation>> {
    let c = GithubAccountColumns::at(0);
    let columns = (row.at::<Option<u64>>(c.app_id)?, row.at(c.installation_id)?, row.at(c.installed_on_id)?);
    let (Some(app), Some(id), Some(on_id)) = columns else { return Ok(None) };
    Ok(Some(GithubInstallation {
        app: GithubAppId::new(app),
        id: GithubInstallationId::new(id),
        on: GithubUserNumber { id: GithubUserId::new(on_id) },
    }))
}

/// Oldest first.
pub(in super::super) fn github_accounts(conn: &Connection) -> rusqlite::Result<Vec<GithubAccount>> {
    let mut statement =
        conn.prepare_cached(&format!("SELECT {} FROM github_accounts ORDER BY rowid", GithubAccountColumns::LIST))?;
    statement.query_map([], |row| account_at(row).map(|(account, _)| account))?.collect()
}

pub(super) fn row_of(
    conn: &Connection,
    id: &GithubAccountId,
) -> rusqlite::Result<Option<(GithubAccount, Option<LoginFile>)>> {
    conn.query_row(
        &format!("SELECT {} FROM github_accounts WHERE id = ?", GithubAccountColumns::LIST),
        [id.as_str()],
        account_at,
    )
    .optional()
}

impl Store {
    pub(crate) fn has_github_accounts(&self) -> Result<bool, StoreError> {
        let conn = lock(&self.reader);
        Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM github_accounts)", [], OneValue::read)?)
    }

    pub(crate) fn github_account_ids(&self) -> Result<HashSet<GithubAccountId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare("SELECT id FROM github_accounts")?;
        let ids = statement.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(GithubAccountId::from)).collect::<rusqlite::Result<_>>()?)
    }

    /// Oldest first.
    pub(crate) fn list_github_accounts(&self) -> Result<Vec<GithubAccount>, StoreError> {
        Ok(github_accounts(&lock(&self.reader))?)
    }

    pub(crate) fn github_account(&self, id: &GithubAccountId) -> Result<Option<GithubAccount>, StoreError> {
        Ok(row_of(&lock(&self.reader), id)?.map(|(account, _)| account))
    }

    /// `None` while it holds none. Refused when there's no such account.
    pub(crate) fn github_login_file(&self, id: &GithubAccountId) -> Result<Option<LoginFile>, StoreError> {
        let row = row_of(&lock(&self.reader), id)?;
        let (_, file) = row.ok_or_else(|| StoreError::NotFound { kind: "GitHub account", id: id.to_string() })?;
        Ok(file)
    }

    /// Oldest first, for the hub's daily read of who each is on GitHub.
    pub(crate) fn github_accounts_and_files(&self) -> Result<Vec<(GithubAccount, Option<LoginFile>)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement =
            conn.prepare_cached(&format!("SELECT {} FROM github_accounts ORDER BY rowid", GithubAccountColumns::LIST))?;
        Ok(statement.query_map([], account_at)?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn held_github_logins(&self) -> Result<Vec<(GithubAccountId, LoginFile)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM github_accounts WHERE login_file IS NOT NULL",
            GithubAccountColumns::LIST
        ))?;
        let rows = statement.query_map([], account_at)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter_map(|(account, file)| Some((account.id, file?))).collect())
    }

    /// The login file each GitHub account names, for the hub to make the files and the rows agree as it starts. `None`
    /// for a row that names one but doesn't hold it, which tidying clears.
    pub(crate) fn github_login_files(&self) -> Result<Vec<(GithubAccountId, Option<LoginFile>)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM github_accounts WHERE login_file IS NOT NULL",
            GithubAccountColumns::LIST
        ))?;
        let rows = statement.query_map([], |row| account_at(row).map(|(account, file)| (account.id, file)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records the login on its account, as [`connect_login`] says. On disk before this returns, so a login the hub
    /// said it holds isn't lost to a power cut, and the hub lets go of the replaced login's file only after.
    pub(crate) fn connect_github_login(
        &self,
        connecting: &GithubConnecting<'_>,
    ) -> Result<GithubConnected, StoreError> {
        self.lasting(|tx| connect_login(tx, connecting, self.browser))
    }

    /// Oldest first: sign-ins with GitHub, for renewing each before its token ends, and `gh`'s, for reading its token.
    pub(crate) fn held_github_logins_of(
        &self,
        how: GithubLoginKind,
    ) -> Result<Vec<(GithubAccount, LoginFile)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM github_accounts WHERE login_kind = ? AND login_file IS NOT NULL ORDER BY rowid",
            GithubAccountColumns::LIST
        ))?;
        let rows = statement.query_map([text_of(&how)], account_at)?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter_map(|(account, file)| Some((account, file?))).collect())
    }

    /// Returns the record when that changed it. Not synced, since the file is what lasts: a row a power cut takes back
    /// says the login ends when it did, so it's renewed again.
    pub(crate) fn renew_github_sign_in(
        &self,
        id: &GithubAccountId,
        ends_at_ms: Option<i64>,
    ) -> Result<Option<GithubAccount>, StoreError> {
        let conn = lock(&self.writer);
        let changed = conn.execute(
            "UPDATE github_accounts SET login_ends_at_ms = ? WHERE id = ? AND login_file IS NOT NULL",
            params![ends_at_ms, id.as_str()],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(row_of(&conn, id)?.map(|(account, _)| account))
    }

    /// Marks the account's login as needing a sign-in, as when GitHub has refused what renews a sign-in's token.
    /// Returns the record when that changed it.
    pub(crate) fn github_login_needs_sign_in(&self, id: &GithubAccountId) -> Result<Option<GithubAccount>, StoreError> {
        let conn = lock(&self.writer);
        let changed = conn.execute(
            "UPDATE github_accounts SET login_needs_sign_in = 1
                 WHERE id = ? AND login_file IS NOT NULL AND login_needs_sign_in = 0",
            [id.as_str()],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(row_of(&conn, id)?.map(|(account, _)| account))
    }

    /// Keeping the rest of its record, and returns the record when that changed it. The hub lets go of the login's file
    /// first, so a power cut that takes this back leaves a row naming a file that's gone, which is cleared as the hub
    /// next starts.
    pub(crate) fn clear_github_login(&self, id: &GithubAccountId) -> Result<Option<GithubAccount>, StoreError> {
        let conn = lock(&self.writer);
        let changed = conn.execute(
            "UPDATE github_accounts
                 SET login_kind = NULL, login_file = NULL, login_connected_at_ms = NULL, login_ends_at_ms = NULL,
                     login_needs_sign_in = 0
                 WHERE id = ? AND login_file IS NOT NULL",
            [id.as_str()],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(row_of(&conn, id)?.map(|(account, _)| account))
    }

    /// Its record and the settings' naming it as the default, in one transaction. `None` when there's no such account.
    /// The hub lets go of the login's file first, so a power cut that takes this back leaves a row naming a file that's
    /// gone, which is removed as the hub next starts.
    pub(crate) fn remove_github_account(&self, id: &GithubAccountId) -> Result<Option<GithubRemoved>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let Some((account, _)) = row_of(&tx, id)? else { return Ok(None) };
        let was_default =
            tx.execute("UPDATE hub_settings SET github_account_id = NULL WHERE github_account_id = ?", [id.as_str()])?;
        tx.execute("DELETE FROM github_accounts WHERE id = ?", [id.as_str()])?;
        let rev = current_rev(&tx)?;
        let settings = if was_default > 0 { Some(hub_settings(&tx, self.browser)?) } else { None };
        tx.commit()?;
        Ok(Some(GithubRemoved { account, rev, settings }))
    }
}

/// The settings are there when it was the default, which then name none.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct GithubRemoved {
    pub(crate) account: GithubAccount,
    pub(crate) rev: Rev,
    pub(crate) settings: Option<HubSettings>,
}

/// Makes the account's record if it has none. The first GitHub account the hub has a record of becomes the default, in
/// the same transaction, and the settings that says are as `browser` has them said.
pub(in super::super) fn connect_login(
    tx: &Transaction<'_>,
    connecting: &GithubConnecting<'_>,
    browser: HubBrowser,
) -> rusqlite::Result<GithubConnected> {
    let GithubConnecting { account: id, user, how, file, connected_at_ms, ends_at_ms, installation } = *connecting;
    let first = !tx.query_row("SELECT EXISTS (SELECT 1 FROM github_accounts)", [], OneValue::read::<bool>)?;
    let replaced = row_of(tx, id)?.and_then(|(_, file)| file);
    tx.execute(
        "INSERT INTO github_accounts
             (id, user_id, login_kind, login_file, login_connected_at_ms, login_ends_at_ms, login_needs_sign_in,
              app_id, installation_id, installed_on_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9)
             ON CONFLICT (id) DO UPDATE
             SET user_id = excluded.user_id, login_kind = excluded.login_kind,
                 login_file = excluded.login_file, login_connected_at_ms = excluded.login_connected_at_ms,
                 login_ends_at_ms = excluded.login_ends_at_ms, login_needs_sign_in = 0, app_id = excluded.app_id,
                 installation_id = excluded.installation_id, installed_on_id = excluded.installed_on_id",
        params![
            id.as_str(),
            user.id.get(),
            text_of(&how),
            file.as_str(),
            connected_at_ms,
            ends_at_ms,
            installation.map(|installation| installation.app.get()),
            installation.map(|installation| installation.id.get()),
            installation.map(|installation| installation.on.id.get()),
        ],
    )?;
    if first {
        tx.execute("UPDATE hub_settings SET github_account_id = ?", [id.as_str()])?;
    }
    let settings = if first { Some(hub_settings(tx, browser)?) } else { None };
    let (account, _) = row_of(tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    Ok(GithubConnected { account, replaced, settings })
}

/// The oldest if there were several, whose login a sign-in as that user renews.
pub(in super::super) fn signed_in_as(
    tx: &Transaction<'_>,
    user: &GithubUser,
) -> rusqlite::Result<Option<GithubAccountId>> {
    let found = tx.query_row(
        "SELECT id FROM github_accounts WHERE user_id = ? AND login_kind = ? AND login_file IS NOT NULL
             ORDER BY rowid LIMIT 1",
        params![user.id.get(), text_of(&GithubLoginKind::SignIn)],
        OneValue::read::<String>,
    );
    Ok(found.optional()?.map(GithubAccountId::from))
}

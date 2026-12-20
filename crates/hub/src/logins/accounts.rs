use std::path::Path;
use std::sync::Arc;

use protocol::client::accounts::AccountConnect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Account, AccountId, AgentKind, AgentLogin, HubSettings, LoginDescription, LoginToken};
use tool_sign_in::chatgpt::Session;

use super::secret::Secret;
use crate::login_files::{LoginFiles, SecretsInMemory};
use crate::pasted_token::pasted_token;
use crate::store::{Connected, Connecting, IdFrom, Placed, Store, StoreError};

/// Longer than any name a person gives an account, which every client is sent on its record.
const MAX_NAME_BYTES: usize = 200;

/// One at a time, under its files' lock, so none finds another half done. Synchronous, and only called off the async
/// threads.
pub(crate) struct Logins {
    pub(super) store: Arc<Store>,
    pub(super) files: LoginFiles<Secret>,
}

#[derive(Debug)]
pub(crate) struct Handed {
    pub(crate) account: AccountId,
    pub(crate) login: AgentLogin,
    pub(crate) supplied: protocol::event::diagnostic::SuppliedLogin,
    pub(crate) placed: Placed,
}

pub(crate) struct Connect {
    pub(super) agent: AgentKind,
    pub(super) name: String,
    pub(super) token: LoginToken,
    /// `None` for a new one, or the one already holding the token.
    pub(super) account: Option<AccountId>,
    /// For an account whose token doesn't say whose it is. `-login-` after the kind's name, which no adapter writes,
    /// keeps it apart from an adapter's ID.
    pub(super) new_id: AccountId,
    pub(super) connected_at_ms: i64,
    pub(super) ends_at_ms: Option<i64>,
}

impl Connect {
    /// Trims the token and the name, since what's pasted often ends in a line break.
    pub(crate) fn new(asked: AccountConnect, login: &LoginDescription, connected_at_ms: i64) -> Result<Self, ApiError> {
        let AccountConnect { agent, name, token, account } = asked;
        let name = name.trim();
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "the account needs a name, of at most 200 bytes"));
        }
        let token = pasted_token(token.as_str())?;
        Ok(Self {
            agent,
            name: name.to_string(),
            token: LoginToken::new(token),
            account,
            new_id: AccountId::from(format!("{}-login-{}", agent.as_str(), uuid::Uuid::new_v4())),
            connected_at_ms,
            ends_at_ms: login.lasts_ms.map(|lasts_ms| connected_at_ms.saturating_add(lasts_ms)),
        })
    }
}

/// An account after a change to it, with whether it changed, so the hub announces only what did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AccountChange {
    pub(crate) account: Account,
    pub(crate) changed: bool,
    pub(crate) defaults: Option<HubSettings>,
}

impl Logins {
    pub(crate) fn new(store: Arc<Store>, data_dir: &Path) -> Self {
        Self::with_files(store, LoginFiles::new(data_dir))
    }

    pub(crate) fn in_memory(store: Arc<Store>, secrets: SecretsInMemory) -> Self {
        Self::with_files(store, LoginFiles::in_memory(secrets))
    }

    fn with_files(store: Arc<Store>, files: LoginFiles<Secret>) -> Self {
        Self { store, files }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed_account(&self, account: &Account, token: Option<LoginToken>) -> Result<(), ApiError> {
        let files = self.files.lock();
        if account.held_login.is_some() {
            let secret = token.unwrap_or_else(|| LoginToken::new("seeded-token"));
            files.connect(&Secret::Token(secret), |file| {
                self.store.seed_account(account, Some(file))?;
                Ok(((), None))
            })
        } else {
            self.store.seed_account(account, None)?;
            Ok(())
        }
    }

    /// A token it already holds changes only the name of the account that holds it, when that's the account named, and
    /// is refused under another name. Otherwise as [`Locked::connect`](crate::login_files::Locked::connect) says.
    pub(crate) fn connect(&self, connect: &Connect) -> Result<AccountChange, ApiError> {
        let files = self.files.lock();
        let held = self.store.held_logins(connect.agent)?.into_iter().map(|held| (held.account, held.file));
        let secret = Secret::Token(connect.token.clone());
        let id = match (&connect.account, files.holding(held, &secret)) {
            (None, Some(holding)) => return self.connected_already(&holding, &connect.name),
            (None, None) => &connect.new_id,
            (Some(id), holding) => {
                self.renewable(id, connect.agent)?;
                match holding {
                    Some(holding) if holding == *id => return self.rename(id, &connect.name),
                    Some(other) => {
                        let message = format!("the account {other} holds that token already");
                        return Err(ApiError::new(ErrorCode::Conflict, message));
                    }
                    None => id,
                }
            }
        };
        let (account, defaults) = files.connect(&secret, |file| {
            let connecting = Connecting {
                account: id,
                agent: connect.agent,
                name: &connect.name,
                file,
                connected_at_ms: connect.connected_at_ms,
                ends_at_ms: connect.ends_at_ms,
                registration: None,
            };
            let Connected { account, replaced, defaults } = self.store.connect_login(&connecting)?;
            Ok(((account, defaults), replaced))
        })?;
        Ok(AccountChange { account, changed: true, defaults })
    }

    /// The file goes first, as [`Locked::disconnect`](crate::login_files::Locked::disconnect) says.
    pub(crate) fn disconnect(&self, id: &AccountId) -> Result<(AccountChange, Option<Box<Session>>), ApiError> {
        let files = self.files.lock();
        if let Some(file) = self.store.login_row(id)?.file {
            // An unreadable file mustn't stop the person removing their login from this hub.
            let revoke = match files.read(&file).ok().and_then(crate::login_files::Stored::secret) {
                Some(Secret::ChatGpt(session)) => Some(session),
                Some(Secret::Token(_)) | None => None,
            };
            if let Some(account) = files.disconnect(&file, || Ok(self.store.clear_login(id)?))? {
                return Ok((AccountChange { account, changed: true, defaults: None }, revoke));
            }
        }
        Ok((AccountChange { account: self.record(id)?, changed: false, defaults: None }, None))
    }

    /// Tidies the logins' files as the hub starts, as [`Locked::tidy`](crate::login_files::Locked::tidy) says.
    pub(crate) fn tidy(&self) -> Result<(), ApiError> {
        let files = self.files.lock();
        files.tidy(self.store.login_files()?, |id| {
            self.store.clear_login(id)?;
            Ok(())
        })
    }

    /// Refused for an account with no record, or whose ID the hub didn't choose for a login of this kind, since nothing
    /// says the token is that account's.
    pub(super) fn renewable(&self, id: &AccountId, agent: AgentKind) -> Result<(), ApiError> {
        if self.store.login_row(id)?.id_from == IdFrom::Hub(agent) {
            return Ok(());
        }
        let message =
            "the hub didn't choose that account's ID for a login of that kind, so nothing says the token is its";
        Err(ApiError::new(ErrorCode::InvalidRequest, message))
    }

    /// Under the same name it's the same again, as when a client didn't hear the answer, so nothing changes. Under
    /// another it's refused: the person means to add an account, and renaming the one holding the token would look as
    /// if they had.
    pub(super) fn connected_already(&self, holding: &AccountId, name: &str) -> Result<AccountChange, ApiError> {
        let account = self.record(holding)?;
        if account.name.as_deref() == Some(name) {
            return Ok(AccountChange { account, changed: false, defaults: None });
        }
        let called = account.name.as_deref().unwrap_or(holding.as_str());
        Err(ApiError::new(ErrorCode::Conflict, format!("that token is connected already, as {called}")))
    }

    pub(super) fn rename(&self, id: &AccountId, name: &str) -> Result<AccountChange, ApiError> {
        Ok(match self.store.rename_account(id, name)? {
            Some(account) => AccountChange { account, changed: true, defaults: None },
            None => AccountChange { account: self.record(id)?, changed: false, defaults: None },
        })
    }

    pub(crate) fn record(&self, id: &AccountId) -> Result<Account, ApiError> {
        let found = self.store.account(id)?;
        Ok(found.ok_or_else(|| StoreError::NotFound { kind: "account", id: id.to_string() })?)
    }
}

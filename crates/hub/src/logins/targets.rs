//! All of it durable hub state, never inferred from the worker's machine or renewal order.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AgentKind, AgentSignIn};

use super::automatic::{self, Candidate, Heard};
use super::secret::Secret;
use super::{Handed, Logins};
use crate::error::internal;
use crate::login_files::Locked;
use crate::store::{Held, Placed, SessionLogin};

/// The account a launch is to run under, with why it's that one, since what the person can do about one that can't be
/// used depends on it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Session(AccountId),
    Default(AccountId),
    Automatic(AccountId),
}

impl Target {
    fn account(&self) -> &AccountId {
        match self {
            Target::Session(account) | Target::Default(account) | Target::Automatic(account) => account,
        }
    }

    fn needs_a_login(&self, called: &str) -> String {
        match self {
            Target::Session(_) => format!(
                "this chat's account {called} needs a login; renew or reconnect it in Agents, or move the chat to \
                 another account"
            ),
            Target::Default(_) => format!(
                "the default account {called} needs a login; renew or reconnect it in Agents, or choose another \
                 default"
            ),
            Target::Automatic(_) => format!(
                "{called}, which Automatic chose, needs a login; renew or reconnect it in Agents, or disconnect it"
            ),
        }
    }
}

const NO_LOGIN_WORKS: &str =
    "no account added for this kind has a login that works; renew or reconnect one in Agents, or choose an account";

#[derive(Debug)]
pub(crate) enum Launching {
    Handed(Handed),
    /// Its machine's login, for a chat on the ambient login, or on none of a kind with no default.
    Ambient,
    NoAccountToSpare,
}

/// Enough to identify the catalog, without opening a login file.
pub(crate) struct Selected {
    pub(crate) account: AccountId,
    pub(crate) sign_in: Option<AgentSignIn>,
}

/// Default login decision for a new chat, keeping temporary out-of-usage distinct from missing or expired credentials.
pub(crate) enum DefaultChoice {
    Ambient,
    Account(Selected),
    OutOfUsage(String),
    Unavailable(String),
}

enum Aim {
    At(Target),
    Ambient,
    NoAccountToSpare,
}

pub(crate) const NO_ACCOUNT_TO_SPARE: &str =
    "no account has usage to spare: each is down to what it reserves of its week, or has used all of a limit";

/// The message names only the account, since it isn't the chat's account yet.
fn needs_a_login_first(called: &str) -> String {
    format!("{called} needs a login; renew or reconnect it in Agents first")
}

impl Logins {
    /// A move needs a working login now. A saved default can wait for renewal.
    pub(crate) fn can_move_to(&self, agent: AgentKind, account: &AccountId, now_ms: i64) -> Result<(), ApiError> {
        let files = self.files.lock();
        self.renewable(account, agent)?;
        self.available(&files, agent, account, now_ms, needs_a_login_first).map(drop)
    }

    pub(crate) fn default_choice(
        &self,
        agent: AgentKind,
        heard: &Heard,
        now_ms: i64,
    ) -> Result<DefaultChoice, ApiError> {
        self.choice(agent, &SessionLogin::NoneYet, heard, now_ms)
    }

    pub(crate) fn selected(
        &self,
        agent: AgentKind,
        on: &SessionLogin,
        heard: &Heard,
        now_ms: i64,
    ) -> Result<Option<Selected>, ApiError> {
        match self.choice(agent, on, heard, now_ms)? {
            DefaultChoice::Ambient => Ok(None),
            DefaultChoice::Account(selected) => Ok(Some(selected)),
            DefaultChoice::OutOfUsage(message) | DefaultChoice::Unavailable(message) => {
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
        }
    }

    fn choice(
        &self,
        agent: AgentKind,
        on: &SessionLogin,
        heard: &Heard,
        now_ms: i64,
    ) -> Result<DefaultChoice, ApiError> {
        let _files = self.files.lock();
        let target = match self.target(agent, on, heard, now_ms) {
            Ok(Aim::At(target)) => target,
            Ok(Aim::Ambient) => return Ok(DefaultChoice::Ambient),
            Ok(Aim::NoAccountToSpare) => return Ok(DefaultChoice::OutOfUsage(NO_ACCOUNT_TO_SPARE.into())),
            Err(error) if error.code == ErrorCode::Conflict => return Ok(DefaultChoice::Unavailable(error.message)),
            Err(error) => return Err(error),
        };
        let account = target.account();
        if let Some(held) = self.active_login(agent, account, now_ms)? {
            return Ok(DefaultChoice::Account(Selected { account: held.account, sign_in: held.sign_in }));
        }
        let record = self.record(account)?;
        let called = record.name.as_deref().unwrap_or(account.as_str());
        Ok(DefaultChoice::Unavailable(target.needs_a_login(called)))
    }

    fn active_login(&self, agent: AgentKind, account: &AccountId, now_ms: i64) -> Result<Option<Held>, ApiError> {
        Ok(self
            .store
            .held_logins(agent)?
            .into_iter()
            .find(|held| held.account == *account && held.login.works_at(now_ms)))
    }

    /// One whose login can't be used fails closed. A chat on the ambient login is handed none, whatever the default is,
    /// and so is one on none of a kind with no default, which goes on the ambient login once its worker says whose that
    /// is.
    pub(crate) fn to_hand(
        &self,
        agent: AgentKind,
        on: &SessionLogin,
        heard: &Heard,
        now_ms: i64,
    ) -> Result<Option<Handed>, ApiError> {
        match self.to_launch(agent, on, heard, now_ms)? {
            Launching::Handed(handed) => Ok(Some(handed)),
            Launching::Ambient => Ok(None),
            Launching::NoAccountToSpare => Err(ApiError::new(ErrorCode::Conflict, NO_ACCOUNT_TO_SPARE)),
        }
    }

    /// Works out what a chat launches on as [`Logins::to_hand`] does, but with Automatic finding no account to spare
    /// said apart, since the chat says so.
    pub(crate) fn to_launch(
        &self,
        agent: AgentKind,
        on: &SessionLogin,
        heard: &Heard,
        now_ms: i64,
    ) -> Result<Launching, ApiError> {
        let files = self.files.lock();
        let target = match self.target(agent, on, heard, now_ms)? {
            Aim::At(target) => target,
            Aim::Ambient => return Ok(Launching::Ambient),
            Aim::NoAccountToSpare => return Ok(Launching::NoAccountToSpare),
        };
        let handed = self.available(&files, agent, target.account(), now_ms, |called| target.needs_a_login(called))?;
        let placed = if matches!(target, Target::Automatic(_)) { Placed::Automatically } else { Placed::ByDefault };
        Ok(Launching::Handed(Handed { placed, ..handed }))
    }

    fn target(&self, agent: AgentKind, on: &SessionLogin, heard: &Heard, now_ms: i64) -> Result<Aim, ApiError> {
        match on {
            SessionLogin::Hub(account) => return Ok(Aim::At(Target::Session(account.clone()))),
            SessionLogin::Ambient => return Ok(Aim::Ambient),
            SessionLogin::NoneYet => {}
        }
        let settings = self.store.hub_settings()?;
        let default = settings.account_defaults.unwrap_or_default().into_iter().find(|choice| choice.agent == agent);
        Ok(match default {
            Some(choice) if choice.automatic => self
                .automatic(agent, heard, now_ms)?
                .map_or(Aim::NoAccountToSpare, |account| Aim::At(Target::Automatic(account))),
            Some(choice) => Aim::At(Target::Default(choice.account)),
            None => Aim::Ambient,
        })
    }

    /// Refused with `Conflict` when none has a login that works, since renewing or reconnecting one is what helps, and
    /// `None` when none has usage to spare.
    fn automatic(&self, agent: AgentKind, heard: &Heard, now_ms: i64) -> Result<Option<AccountId>, ApiError> {
        let mut accounts = Vec::new();
        for held in self.store.held_logins(agent)? {
            accounts.extend(self.store.account(&held.account)?);
        }
        if !accounts.iter().any(|account| account.works_for(agent, now_ms)) {
            return Err(ApiError::new(ErrorCode::Conflict, NO_LOGIN_WORKS));
        }
        let at_work = self.store.at_work_on_accounts()?;
        let candidates: Vec<Candidate<'_>> = accounts
            .iter()
            .map(|account| Candidate {
                account,
                limits: heard.get(&account.id).map_or(&[], Vec::as_slice),
                working: at_work.get(&account.id).copied().unwrap_or_default(),
            })
            .collect();
        Ok(automatic::choose(agent, &candidates, now_ms).cloned())
    }

    /// Refused with `Conflict`, saying what `needs_a_login` says, when it can't be used.
    fn available(
        &self,
        files: &Locked<'_, Secret>,
        agent: AgentKind,
        account: &AccountId,
        now_ms: i64,
        needs_a_login: impl Fn(&str) -> String,
    ) -> Result<Handed, ApiError> {
        let record = self.record(account)?;
        let called = record.name.as_deref().unwrap_or(account.as_str());
        let unavailable = || ApiError::new(ErrorCode::Conflict, needs_a_login(called));
        let Held { file, .. } = self.active_login(agent, account, now_ms)?.ok_or_else(unavailable)?;
        let secret = files
            .read(&file)
            .map_err(|e| internal(format!("couldn't read {called}'s login: {e}")))?
            .secret()
            .ok_or_else(unavailable)?;
        let (login, supplied) = secret.for_worker();
        Ok(Handed { account: account.clone(), login, supplied, placed: Placed::ByDefault })
    }
}

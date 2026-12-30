use std::sync::Arc;

use protocol::client::accounts::AccountConnect;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Account, AccountId, AgentKind, ChatId, LoginDescription, RunId};
use tracing::error;

use super::super::{Hub, off_thread};
use crate::hub::observations::AccountLimits;
use crate::logins::{AccountChange, Connect, Handed, Launching, Logins, Selected};
use crate::scheduling::{LetGo, Why};
use crate::store::{ChatLogin, InTheWay};

impl Hub {
    /// This account's lists of models are let go of, since a reconnected login can be another plan's.
    pub(crate) async fn account_connect(&self, asked: AccountConnect) -> Result<Account, ApiError> {
        let login = self.login_of(asked.agent)?;
        let connect = Connect::new(asked, &login, self.now_ms())?;
        let observations = self.holding_observations().await;
        let change = self.on_logins(move |logins| logins.connect(&connect)).await?;
        let id = change.account.id.clone();
        observations.forget_model_lists(|key| key.account() == Some(&id)).await;
        Ok(self.announce_account(change))
    }

    pub(crate) async fn account_disconnect(&self, id: AccountId) -> Result<Account, ApiError> {
        let _gate = self.plans.serial(&id).await;
        let gone = id.clone();
        let observations = self.holding_observations().await;
        let (change, revoke) = self.on_logins(move |logins| logins.disconnect(&id)).await?;
        observations.forget_model_lists(|key| key.account() == Some(&gone)).await;
        let account = self.announce_account(change);
        if let Some(session) = revoke {
            self.revoke_plan(&session).await?;
        }
        Ok(account)
    }

    pub(super) fn check_login(&self, agent: AgentKind) -> Result<(), ApiError> {
        if self.agent(agent)?.accepts_login() {
            Ok(())
        } else {
            Err(ApiError::new(ErrorCode::InvalidRequest, "the hub can hold no login for that kind of agent"))
        }
    }

    pub(super) fn login_of(&self, agent: AgentKind) -> Result<LoginDescription, ApiError> {
        let refused = || ApiError::new(ErrorCode::InvalidRequest, "the hub can hold no login for that kind of agent");
        self.agent(agent)?.login.clone().ok_or_else(refused)
    }

    /// A failure leaves them as they are until the next start, which costs little: a file no row names is never read,
    /// and a launch handed a login whose token is gone fails, saying so. Not starting the hub would cost every
    /// workspace.
    pub(crate) async fn tidy_logins(&self) {
        if let Err(e) = self.on_logins(Logins::tidy).await {
            error!(
                name: "login.files_disagree",
                error = e.message,
                "Couldn't make the logins' files and the accounts agree"
            );
        }
        self.tidy_github_logins().await;
        self.tidy_tool_servers().await;
    }

    pub(crate) async fn launching(self: &Arc<Self>, agent: AgentKind, on: ChatLogin) -> Result<Launching, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        let launch = self.on_logins(move |logins| logins.to_launch(agent, &on, &heard, clock.now_ms())).await?;
        match launch {
            Launching::Handed(handed) => self.fresh(handed).await.map(Launching::Handed),
            other @ (Launching::Ambient | Launching::NoAccountToSpare) => Ok(other),
        }
    }

    pub(crate) async fn selected_login(&self, agent: AgentKind, on: ChatLogin) -> Result<Option<Selected>, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        self.on_logins(move |logins| logins.selected(agent, &on, &heard, clock.now_ms())).await
    }

    /// `None` for a chat on the ambient login. The hub's login wins over ambient credentials on every provider.
    pub(crate) async fn login_for(
        self: &Arc<Self>,
        agent: AgentKind,
        on: ChatLogin,
    ) -> Result<Option<Handed>, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        let handed = self.on_logins(move |logins| logins.to_hand(agent, &on, &heard, clock.now_ms())).await?;
        match handed {
            Some(handed) => self.fresh(handed).await.map(Some),
            None => Ok(None),
        }
    }

    /// The running agent keeps its login until it exits. Return its ID if ending it needs confirmation.
    pub(crate) async fn assign_account(
        self: &Arc<Self>,
        id: ChatId,
        account: AccountId,
        interrupt: Option<RunId>,
    ) -> Result<Option<RunId>, ApiError> {
        let chat = self.scheduler(&id).await?;
        let (agent, _) = self.blocking(move |store| store.chat_login(&id)).await?;
        let changed = || ApiError::new(ErrorCode::Conflict, "the chat's agent changed");
        let try_move = async || {
            self.can_move_to(agent, account.clone()).await?;
            match chat.move_to(agent, account.clone()).await? {
                Ok(()) => Ok(None),
                Err(InTheWay::Run(run)) => Ok(Some(run)),
                Err(InTheWay::AgentChanged) => Err(changed()),
                Err(InTheWay::LoginChanged) => Err(ApiError::new(ErrorCode::Conflict, "the account needs a login")),
                Err(InTheWay::Launch) => {
                    let starting = "the chat's agent may be starting, so try again once its machine has answered";
                    Err(ApiError::new(ErrorCode::Conflict, starting))
                }
            }
        };
        let Some(run) = try_move().await? else { return Ok(None) };
        if interrupt.is_some_and(|confirmed| confirmed != run) {
            return Err(changed());
        }
        let waiting = match chat.let_go_of(run, interrupt.is_some(), Why::AnotherAccount).await? {
            LetGo::Interrupts { .. } => return Ok(Some(run)),
            LetGo::Ended { waiting } => waiting,
            LetGo::NotRunning => false,
        };
        if try_move().await?.is_some() {
            return Err(changed());
        }
        // Only a running agent can hear the result of a wait.
        if waiting {
            chat.start_agent().await?;
        }
        Ok(None)
    }

    pub(crate) async fn can_move_to(&self, agent: AgentKind, account: AccountId) -> Result<(), ApiError> {
        self.check_login(agent)?;
        let clock = self.clock().clone();
        self.on_logins(move |logins| logins.can_move_to(agent, &account, clock.now_ms())).await
    }

    pub(super) fn announce_account(&self, AccountChange { account, changed, defaults }: AccountChange) -> Account {
        if changed {
            self.notify(HubNotice::Account(account.clone()));
        }
        if let Some(settings) = defaults {
            self.notify(HubNotice::HubSettings(settings));
        }
        account
    }

    pub(in crate::hub) async fn on_logins<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Logins) -> Result<T, ApiError> + Send + 'static,
    {
        let logins = Arc::clone(&self.logins);
        off_thread(move || f(&logins)).await
    }
}

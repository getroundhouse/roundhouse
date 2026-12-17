use std::sync::Arc;

use protocol::client::accounts::{AccountConnect, AccountSetAutomatic, AccountSetDefault, AccountSetReserve};
use protocol::client::sessions::SessionAssignAccount;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Account, AccountId, AgentKind, HubSettings, LoginDescription, Session};
use tracing::error;

use super::super::{Hub, off_thread};
use crate::hub::observations::AccountLimits;
use crate::logins::{AccountChange, Connect, Handed, Launching, Logins, Selected};
use crate::store::SessionLogin;

impl Hub {
    /// The kind's lists of models are let go of, since the login can be another plan's.
    pub(crate) async fn account_connect(&self, asked: AccountConnect) -> Result<Account, ApiError> {
        let (login, agent) = (self.login_of(asked.agent)?, asked.agent);
        let connect = Connect::new(asked, &login, self.now_ms())?;
        let observations = self.holding_observations().await;
        let change = self.on_logins(move |logins| logins.connect(&connect)).await?;
        observations.forget_model_lists(|key| key.agent() == agent).await;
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

    pub(crate) async fn account_set_reserve(&self, asked: AccountSetReserve) -> Result<Account, ApiError> {
        let AccountSetReserve { account, reserve } = asked;
        let change = self.on_logins(move |logins| logins.set_reserve(&account, reserve)).await?;
        Ok(self.announce_account(change))
    }

    fn check_login(&self, agent: AgentKind) -> Result<(), ApiError> {
        if self.agent(agent)?.accepts_login() {
            Ok(())
        } else {
            Err(ApiError::new(ErrorCode::InvalidRequest, "the hub can hold no login for that kind of agent"))
        }
    }

    fn login_of(&self, agent: AgentKind) -> Result<LoginDescription, ApiError> {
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

    pub(crate) async fn launching(self: &Arc<Self>, agent: AgentKind, on: SessionLogin) -> Result<Launching, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        let launch = self.on_logins(move |logins| logins.to_launch(agent, &on, &heard, clock.now_ms())).await?;
        match launch {
            Launching::Handed(handed) => self.fresh(handed).await.map(Launching::Handed),
            other @ (Launching::Ambient | Launching::NoAccountToSpare) => Ok(other),
        }
    }

    pub(crate) async fn selected_login(
        &self,
        agent: AgentKind,
        on: SessionLogin,
    ) -> Result<Option<Selected>, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        self.on_logins(move |logins| logins.selected(agent, &on, &heard, clock.now_ms())).await
    }

    /// `None` for a chat on the ambient login. The hub's login wins over ambient credentials on every provider.
    pub(crate) async fn login_for(
        self: &Arc<Self>,
        agent: AgentKind,
        on: SessionLogin,
    ) -> Result<Option<Handed>, ApiError> {
        let heard = self.observations.values_of::<AccountLimits>();
        let clock = self.clock().clone();
        let handed = self.on_logins(move |logins| logins.to_hand(agent, &on, &heard, clock.now_ms())).await?;
        match handed {
            Some(handed) => self.fresh(handed).await.map(Some),
            None => Ok(None),
        }
    }

    /// Puts the chat on an account, not through the session's queue, which a prompt waiting on setup holds.
    pub(crate) async fn session_assign_account(
        self: &Arc<Self>,
        asked: SessionAssignAccount,
    ) -> Result<Session, ApiError> {
        let SessionAssignAccount { id, account, force } = asked;
        self.live_session(&id).await?.assign_account(account, force).await
    }

    pub(crate) async fn can_move_to(&self, agent: AgentKind, account: AccountId) -> Result<(), ApiError> {
        self.check_login(agent)?;
        let clock = self.clock().clone();
        self.on_logins(move |logins| logins.can_move_to(agent, &account, clock.now_ms())).await
    }

    pub(crate) async fn account_set_default(&self, asked: AccountSetDefault) -> Result<HubSettings, ApiError> {
        self.check_login(asked.agent)?;
        let agent = asked.agent;
        let clock = self.clock().clone();
        let observations = self.holding_observations().await;
        let settings =
            self.on_logins(move |logins| logins.set_default(asked.agent, &asked.account, clock.now_ms())).await?;
        // A launch that names no account is handed another login now, so its lists of models no longer apply.
        observations.forget_model_lists(|key| key.agent() == agent).await;
        Ok(self.tell_settings(settings))
    }

    pub(crate) async fn account_set_automatic(&self, asked: AccountSetAutomatic) -> Result<HubSettings, ApiError> {
        let agent = asked.agent;
        self.login_of(agent)?;
        let observations = self.holding_observations().await;
        let settings = self.on_logins(move |logins| logins.set_automatic(agent)).await?;
        // A launch that names no account may be handed another login now, so its lists of models no longer apply.
        observations.forget_model_lists(|key| key.agent() == agent).await;
        Ok(self.tell_settings(settings))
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

    pub(super) async fn on_logins<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Logins) -> Result<T, ApiError> + Send + 'static,
    {
        let logins = Arc::clone(&self.logins);
        off_thread(move || f(&logins)).await
    }
}

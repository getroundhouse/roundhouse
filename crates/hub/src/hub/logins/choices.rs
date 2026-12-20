use std::sync::Arc;
use std::time::Instant;

use protocol::client::accounts::Choice;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{AccountId, AgentKind, Reserve};

use crate::hub::{Counted, Hub, off_thread};
use crate::incoming::ClientAccess;

impl Hub {
    pub(crate) async fn choose_default(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        agent: AgentKind,
        choice: Choice,
    ) -> Result<Option<()>, ApiError> {
        access.authorize_registered()?;
        match choice {
            Choice::Account(_) => self.check_login(agent)?,
            Choice::Automatic => {
                self.login_of(agent)?;
            }
        }
        self.change_choice(access, move |hub, access| {
            let settings = hub.store.set_account_default(deadline, || access.authorize_registered(), agent, &choice)?;
            Ok(settings.map(HubNotice::HubSettings))
        })
        .await
    }

    pub(crate) async fn set_reserve(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        account: AccountId,
        reserve: Option<Reserve>,
    ) -> Result<Option<()>, ApiError> {
        self.change_choice(access, move |hub, access| {
            let saved = hub.store.set_reserve(deadline, || access.authorize_registered(), &account, reserve)?;
            Ok(saved.map(HubNotice::Account))
        })
        .await
    }

    async fn change_choice(
        self: &Arc<Self>,
        access: ClientAccess,
        change: impl FnOnce(&Hub, &ClientAccess) -> Result<Option<HubNotice>, ApiError> + Send + 'static,
    ) -> Result<Option<()>, ApiError> {
        let hub = self.clone();
        let count = Counted::request(self);
        // Keep publication with the write even if the caller stops waiting during commit.
        off_thread(move || {
            let _count = count;
            let Some(notice) = change(&hub, &access)? else { return Ok(None) };
            hub.wake_model_catalogs();
            hub.notify(notice);
            access.authorize()?;
            Ok::<_, ApiError>(Some(()))
        })
        .await
    }
}

#[cfg(test)]
impl Hub {
    pub(crate) async fn select_for_test(self: &Arc<Self>, agent: AgentKind, choice: Choice) {
        let answer = self.account_choices().set_default(agent, choice).await.unwrap();
        assert_eq!(answer, protocol::client::accounts::ChoiceOutcome::Saved);
    }

    pub(crate) async fn reserve_all_for_test(self: &Arc<Self>, account: AccountId) {
        let answer = self.account_choices().set_reserve(account, Some(Reserve::ALL.percent())).await.unwrap();
        assert_eq!(answer, protocol::client::accounts::ChoiceOutcome::Saved);
    }

    pub(crate) fn account_choices(self: &Arc<Self>) -> protocol::client::accounts::AgentAccountsClient {
        protocol::client::accounts::AgentAccountsClient::new(
            self.seven_for_test("test", tokio::runtime::Handle::current()),
        )
    }
}

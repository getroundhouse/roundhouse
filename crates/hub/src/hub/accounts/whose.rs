use protocol::client::account_limits::{Heard, OfAccount};
use protocol::client::{ApiError, HubNotice};
use protocol::model::limits::Limit;
use protocol::model::{AccountId, AgentAccount, AgentKind, SessionId, WorkspaceId};
use protocol::worker::AccountFor;
use protocol::worker::one_off::OneOffsClient;
use tokio::sync::watch;
use tracing::error;

use super::limits_heard::{LimitsTold, merged};
use crate::hub::Hub;
use crate::hub::observations::{AccountIdentity, AccountLimits};
use crate::store::{Launched, Scan};
use crate::worker_link::{WorkerLinkId, worker_calls};

worker_calls!(OneOffsClient {
    AccountFor => account -> AgentAccount,
});

impl Hub {
    /// Only the worker that reported the run can say whose machine login it used. A replacement could
    /// name a different account. `None` means the reporting connection can no longer be asked.
    pub(crate) async fn account_of(
        &self,
        workspace_id: &WorkspaceId,
        agent: AgentKind,
        link: WorkerLinkId,
    ) -> Result<Option<AgentAccount>, ApiError> {
        self.ready_workspace(workspace_id).await?;
        let cli_source = self.cli_source(workspace_id, agent).await?;
        let Some(worker) = self.held_link(link).filter(|worker| worker.serves_now(workspace_id)) else {
            return Ok(None);
        };
        worker.call(AccountFor { agent, cli_source, login: None }).await.map(Some)
    }

    /// An account with no record gets one first, since the store keeps nothing of an account without one.
    pub(crate) async fn hear_limits(&self, account: AccountId, told: LimitsTold, heard_at_ms: i64) {
        let kept = account.clone();
        match self.blocking(move |store| store.account_made(&kept)).await {
            Ok(Some(made)) => self.notify(HubNotice::Account(made)),
            Ok(None) => {}
            Err(e) => {
                return error!(
                    name: "account.limits_unkept",
                    %account,
                    error = %e,
                    "Couldn't keep what an agent heard of its account's limits"
                );
            }
        }
        let merge = |held: Option<&Vec<Limit>>| merged(held.map(Vec::as_slice), &told, heard_at_ms);
        self.observation_updated::<AccountLimits>(account, heard_at_ms, merge).await;
    }

    /// Changes each time any account's limits are heard anew or forgotten.
    pub(crate) fn limit_changes(&self) -> watch::Receiver<()> {
        self.observations.changes_of::<AccountLimits>()
    }

    /// Every account an agent has heard limits for, by account, as of one revision.
    pub(crate) async fn limits_heard(&self, scan: Scan) -> Result<Heard, ApiError> {
        // The lock precedes the read of the revision, so no hearing lands between the two.
        let _observations = self.holding_observations().await;
        let through = self.blocking(move |store| store.current_rev_for(&scan)).await?;
        let mut accounts: Vec<OfAccount> = self
            .observations
            .values_of::<AccountLimits>()
            .into_iter()
            .map(|(account, limits)| OfAccount { account, limits })
            .collect();
        accounts.sort_by(|a, b| a.account.cmp(&b.account));
        Ok(Heard { through, accounts })
    }

    /// Returns what it changed of the session's record, for the session to announce, since only it knows how.
    pub(crate) async fn launched_under(
        &self,
        session: &SessionId,
        under: AgentAccount,
        read_at_ms: i64,
    ) -> Result<Launched, ApiError> {
        let id = session.clone();
        let filed = under.clone();
        let logged_in = under.logged_in;
        let mut launched = self.blocking(move |store| store.reported_login(&id, &filed, read_at_ms)).await?;
        if let Some(record) = launched.account.take() {
            self.notify(HubNotice::Account(record));
        }
        if let Some(account) = under.logged_in_as().cloned() {
            let AgentAccount { model_provider, plan, login, email, .. } = under;
            let identity = protocol::model::AccountIdentity { model_provider, plan, login, email };
            self.observation_read::<AccountIdentity>(account, identity, read_at_ms).await.result()?;
        }
        if let Some((agent, provider)) = &launched.ambient_reported {
            self.ambient_login_reported(*agent, provider, logged_in).await;
        }
        Ok(launched)
    }
}

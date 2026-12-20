use std::sync::Arc;

use protocol::client::{ApiError, HubNotice};
use protocol::model::{AccountId, AgentAccount, AgentKind, SessionId, UsageLimit, WorkspaceId};
use protocol::worker::AccountFor;
use tracing::error;

use super::limits_heard::merged;
use crate::hub::Hub;
use crate::hub::observations::{AccountIdentity, AccountLimits};
use crate::store::Launched;

impl Hub {
    /// Asks the workspace's worker for `agent`'s account, only for a workspace that's ready, so asking never starts a
    /// worker for one that's archived or still being made.
    pub(crate) async fn account_of(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        agent: AgentKind,
    ) -> Result<AgentAccount, ApiError> {
        let worktree = self.ready_worktree(workspace_id).await?;
        let cli_source = self.cli_source(workspace_id, agent).await?;
        worktree.link().call(AccountFor { agent, cli_source, login: None }).await
    }

    /// An account with no record gets one first, since the store keeps nothing of an account without one.
    pub(crate) async fn hear_limits(
        &self,
        account: AccountId,
        limits: Vec<UsageLimit>,
        every_models_week: bool,
        heard_at_ms: i64,
    ) {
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
        let merge =
            |held: Option<&Vec<UsageLimit>>| merged(held.map(Vec::as_slice), &limits, every_models_week, heard_at_ms);
        self.observation_updated::<AccountLimits>(account, heard_at_ms, merge).await;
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
        let mut launched = self.blocking(move |store| store.reported_login(&id, &filed, read_at_ms)).await?;
        if let Some(record) = launched.account.take() {
            self.notify(HubNotice::Account(record));
        }
        if let Some(account) = under.logged_in_as().cloned() {
            let AgentAccount { model_provider, plan, login, email, .. } = under;
            let identity = protocol::model::AccountIdentity { model_provider, plan, login, email };
            self.observation_read::<AccountIdentity>(account, identity, read_at_ms).await.result()?;
        }
        Ok(launched)
    }
}

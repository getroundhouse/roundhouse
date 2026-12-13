use std::sync::Arc;
use std::time::Duration;

use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AgentLogin, LoginToken};
use tool_sign_in::chatgpt::{Error, ModelError, Session};

use super::super::Hub;
use super::sign_ins::failed;
use crate::error::internal;
use crate::logins::{AccountChange, Handed};
use crate::store::later_ms;

/// Leave time for a launch, a model list or a title to finish without asking again.
const HEADROOM: Duration = Duration::from_mins(2);

enum Renewed {
    Access(AgentLogin),
    Expired(Box<AccountChange>),
}

impl Hub {
    pub(crate) async fn stop_renewing_plans(&self) {
        *self.plans.renewals_stopped.write().await = true;
    }

    pub(crate) async fn renew_agent_login(
        self: &Arc<Self>,
        session: protocol::model::Session,
        asked: protocol::worker::RenewAgentLogin,
    ) -> Result<AgentLogin, ApiError> {
        let refused = || ApiError::new(ErrorCode::Conflict, "that run has no renewable login");
        let id = session.id.clone();
        let account = self.blocking(move |store| store.run_login(&id, asked.run)).await?.ok_or_else(refused)?;
        if session.hub_account() != Some(&account) {
            return Err(refused());
        }
        self.plan_access(account, Some(asked.refused)).await
    }

    pub(super) async fn revoke_plan(&self, session: &Session) -> Result<(), ApiError> {
        self.plans.service.revoke(session).await.map_err(|_| {
            ApiError::new(
                ErrorCode::Unavailable,
                "Disconnected on the hub. Couldn't confirm that ChatGPT revoked the sign-in.",
            )
        })
    }

    pub(super) async fn fresh(self: &Arc<Self>, mut handed: Handed) -> Result<Handed, ApiError> {
        if handed.access_ends_at_ms.is_some_and(|ends| ends <= later_ms(self.now_ms(), HEADROOM)) {
            handed.login = self.plan_access(handed.account.clone(), None).await?;
        }
        Ok(handed)
    }

    pub(in crate::hub) async fn chatgpt_models(self: &Arc<Self>, account: AccountId) -> Result<ModelCatalog, ApiError> {
        let access = self.plan_access(account.clone(), None).await?.token;
        let service = &self.plans.service;
        let result = match service.models(&access).await {
            Err(ModelError::AccessRefused) => {
                let renewed = self.plan_access(account, Some(access)).await?;
                service.models(&renewed.token).await
            }
            answer => answer,
        };
        result.map_err(|error| ApiError::new(ErrorCode::Unavailable, error.to_string()))
    }

    /// Wait for any renewal already using this refresh token, then read again. If two workers report a refusal,
    /// only the one that still finds the refused access token has to ask the issuer.
    pub(crate) async fn plan_access(
        self: &Arc<Self>,
        account: AccountId,
        refused: Option<LoginToken>,
    ) -> Result<AgentLogin, ApiError> {
        let gate = self.plans.serial(&account).await;
        let id = account.clone();
        let kept = self.on_logins(move |logins| logins.plan(&id)).await?;
        let now = self.now_ms();
        if kept.session.expires_at_ms > later_ms(now, HEADROOM)
            && refused.is_none_or(|token| token.as_str() != kept.session.access.as_str())
        {
            return Ok(AgentLogin { token: LoginToken::new(kept.session.access.as_str()) });
        }
        // A caller can go away during renewal. Saving a rotated token or clearing an expired plan must finish
        // even when forgetting that plan's catalogs cancels the very lookup that asked for renewal.
        let hub = Arc::clone(self);
        let renewing = tokio::spawn(async move {
            let _gate = gate;
            let stopped = hub.plans.renewals_stopped.read().await;
            if *stopped {
                return Err(ApiError::new(ErrorCode::Unavailable, "the hub is stopping"));
            }
            let replacement = hub.plans.service.renew(&kept.session, now).await;
            let renewed = hub
                .on_logins(move |logins| match replacement {
                    Ok(new) => {
                        let token = LoginToken::new(new.access.as_str());
                        logins.replace_plan(&account, &kept, new)?;
                        Ok(Renewed::Access(AgentLogin { token }))
                    }
                    Err(Error::Expired | Error::NoPermission(_)) => {
                        logins.disconnect(&account).map(|(change, _)| Renewed::Expired(Box::new(change)))
                    }
                    Err(error) => Err(failed(&error)),
                })
                .await?;
            match renewed {
                Renewed::Access(login) => Ok(login),
                Renewed::Expired(change) => {
                    let account = hub.announce_account(*change);
                    hub.forget_model_lists(|key| key.account() == Some(&account.id)).await;
                    Err(ApiError::new(ErrorCode::Conflict, "sign in again with ChatGPT in Agents"))
                }
            }
        });
        renewing.await.map_err(|e| internal(e.to_string()))?
    }
}

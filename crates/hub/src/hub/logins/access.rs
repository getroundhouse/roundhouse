use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AgentLogin, LoginToken};
use tool_sign_in::chatgpt::{Error, Session};

use super::super::{Hub, off_thread};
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
    pub(crate) async fn renew_agent_login(
        &self,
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
        self.plans.issuer.revoke(session).await.map_err(|_| {
            ApiError::new(
                ErrorCode::Unavailable,
                "Disconnected on the hub. Couldn't confirm that ChatGPT revoked the sign-in.",
            )
        })
    }

    pub(super) async fn fresh(&self, mut handed: Handed) -> Result<Handed, ApiError> {
        if handed.access_ends_at_ms.is_some_and(|ends| ends <= later_ms(self.now_ms(), HEADROOM)) {
            handed.login = self.plan_access(handed.account.clone(), None).await?;
        }
        Ok(handed)
    }

    /// Wait for any renewal already using this refresh token, then read again. If two workers report a refusal,
    /// only the one that still finds the refused access token has to ask the issuer.
    pub(crate) async fn plan_access(
        &self,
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
        // Once the issuer has rotated a token, losing the worker or its request mustn't lose the replacement.
        let issuer = Arc::clone(&self.plans.issuer);
        let logins = Arc::clone(&self.logins);
        let renewing = tokio::spawn(async move {
            let replacement = issuer.renew(&kept.session, now).await;
            off_thread(move || {
                let _gate = gate;
                match replacement {
                    Ok(new) => {
                        let token = LoginToken::new(new.access.as_str());
                        logins.replace_plan(&account, &kept, new)?;
                        Ok(Renewed::Access(AgentLogin { token }))
                    }
                    Err(Error::Expired | Error::NoPermission(_)) => {
                        logins.disconnect(&account).map(|(change, _)| Renewed::Expired(Box::new(change)))
                    }
                    Err(error) => Err(failed(&error)),
                }
            })
            .await
        });
        match renewing.await.map_err(|e| internal(e.to_string()))?? {
            Renewed::Access(login) => Ok(login),
            Renewed::Expired(change) => {
                let account = self.announce_account(*change);
                self.forget_model_lists(|key| key.account.as_ref() == Some(&account.id)).await;
                Err(ApiError::new(ErrorCode::Conflict, "sign in again with ChatGPT in Agents"))
            }
        }
    }
}

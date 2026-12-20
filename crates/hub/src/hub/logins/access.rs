use std::sync::Arc;
use std::time::Duration;

use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, LoginToken};
use protocol::worker::{RenewAgentLogin, RenewedLogin};
use tool_sign_in::chatgpt::{Error, ModelError, Session};
use tracing::{info, warn};

use super::super::Hub;
use super::sign_ins::failed;
use crate::error::internal;
use crate::logins::{AccountChange, Handed, PlanAccess};
use crate::store::later_ms;

/// The agent can cache a token for the full interval starting at its first use.
const HEADROOM: Duration = RenewAgentLogin::CACHE_FOR.saturating_add(RenewAgentLogin::LAUNCH_WINDOW);

enum Renewed {
    Access(PlanAccess),
    Expired(Box<AccountChange>),
}

impl Hub {
    pub(crate) async fn stop_renewing_plans(&self) {
        *self.plans.renewals_stopped.write().await = true;
    }

    pub(crate) async fn renew_agent_login(
        self: &Arc<Self>,
        session: protocol::model::Session,
        asked: RenewAgentLogin,
    ) -> Result<RenewedLogin, ApiError> {
        let started = tokio::time::Instant::now();
        // Reserve 1 for launch. Keep the opaque ID exact in JSON, independent of the token and attempt.
        let supply = fastrand::u64(2..1 << 53);
        let answer = self.replacement(&session, &asked, supply).await;
        if let Some(live) = self.sessions.lock().live.get(&session.id) {
            use protocol::event::diagnostic::{LoginError, Report, Stage};
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let fact = match (asked.attempt, &answer) {
                // Without the attempt the hub cannot correlate this decision with delivery.
                (None, _) => Report::RecordingGap {},
                (Some(attempt), Ok((access, resolution))) => Report::CredentialSupplied {
                    attempt,
                    supply,
                    expires_at_ms: Some(access.expires_at_ms),
                    changed: access.token != asked.previous,
                    resolution: *resolution,
                    elapsed_ms,
                },
                (Some(attempt), Err(error)) => Report::CredentialFailed {
                    attempt,
                    stage: Stage::Renew,
                    elapsed_ms,
                    code: if matches!(error.code, ErrorCode::Conflict | ErrorCode::Unauthorized | ErrorCode::NotFound) {
                        LoginError::Account
                    } else {
                        LoginError::Renewal
                    },
                },
            };
            live.observe(asked.run, fact);
        }
        answer.map(|(access, _)| RenewedLogin { token: access.token, supply: Some(supply) })
    }

    async fn replacement(
        self: &Arc<Self>,
        session: &protocol::model::Session,
        asked: &RenewAgentLogin,
        supply: u64,
    ) -> Result<(PlanAccess, protocol::event::diagnostic::Renewal), ApiError> {
        let run = asked.run;
        let refused = || ApiError::new(ErrorCode::Conflict, "that run has no renewable login");
        let id = session.id.clone();
        let account = self.blocking(move |store| store.run_login(&id, run)).await?.ok_or_else(refused)?;
        if session.hub_account() != Some(&account) {
            return Err(refused());
        }
        let rejected = (!asked.can_reuse).then(|| asked.previous.clone());
        let (access, resolution) = self.resolve_access(account.clone(), rejected).await.inspect_err(|error| {
            warn!(
                name: "login.plan_replacement_failed",
                session_id = %session.id,
                run = asked.run.get(),
                account_id = %account,
                can_reuse = asked.can_reuse,
                code = ?error.code,
                "Couldn't supply access to the ChatGPT plan"
            );
        })?;
        info!(
            name: "login.plan_replacement",
            session_id = %session.id,
            run = asked.run.get(),
            account_id = %account,
            can_reuse = asked.can_reuse,
            attempt = asked.attempt,
            supply,
            changed = access.token != asked.previous,
            expires_at_ms = access.expires_at_ms,
            "Returning access to the agent's credential command"
        );
        Ok((access, resolution))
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
        if handed.supplied.expires_at_ms.is_some_and(|ends| ends <= later_ms(self.now_ms(), HEADROOM)) {
            let access = self.plan_access(handed.account.clone(), None).await?;
            handed.login.token = access.token;
            handed.supplied.expires_at_ms = Some(access.expires_at_ms);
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
    ) -> Result<PlanAccess, ApiError> {
        self.resolve_access(account, refused).await.map(|(access, _)| access)
    }

    async fn resolve_access(
        self: &Arc<Self>,
        account: AccountId,
        refused: Option<LoginToken>,
    ) -> Result<(PlanAccess, protocol::event::diagnostic::Renewal), ApiError> {
        use protocol::event::diagnostic::Renewal;
        let gate = self.plans.serial(&account).await;
        let id = account.clone();
        let kept = self.on_logins(move |logins| logins.plan(&id)).await?;
        let now = self.now_ms();
        if kept.session.expires_at_ms > later_ms(now, HEADROOM)
            && refused.as_ref().is_none_or(|token| token.as_str() != kept.session.access.as_str())
        {
            let resolution = if refused.is_some() { Renewal::Shared } else { Renewal::Reused };
            return Ok((PlanAccess::of(&kept.session), resolution));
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
            let previous_expires_at_ms = kept.session.expires_at_ms;
            let replacement = hub.plans.service.renew(&kept.session, now).await;
            let account_id = account.clone();
            let renewed = hub
                .on_logins(move |logins| match replacement {
                    Ok(new) => {
                        let access = PlanAccess::of(&new);
                        logins.replace_plan(&account, &kept, new)?;
                        Ok(Renewed::Access(access))
                    }
                    Err(Error::Expired | Error::NoPermission(_)) => {
                        logins.disconnect(&account).map(|(change, _)| Renewed::Expired(Box::new(change)))
                    }
                    Err(error) => Err(failed(&error)),
                })
                .await?;
            match renewed {
                Renewed::Access(access) => {
                    info!(
                        name: "login.plan_renewed",
                        %account_id,
                        previous_expires_at_ms,
                        expires_at_ms = access.expires_at_ms,
                        "Saved renewed access to the ChatGPT plan"
                    );
                    Ok(access)
                }
                Renewed::Expired(change) => {
                    let account = hub.announce_account(*change);
                    hub.holding_observations().await.forget_model_lists(|key| key.account() == Some(&account.id)).await;
                    Err(ApiError::new(ErrorCode::Conflict, "sign in again with ChatGPT in Agents"))
                }
            }
        });
        renewing.await.map_err(|e| internal(e.to_string()))?.map(|access| (access, Renewal::Renewed))
    }
}

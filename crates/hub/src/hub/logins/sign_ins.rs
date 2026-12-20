use std::collections::HashMap;
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use parking_lot::Mutex;
use protocol::capability::settings::ModelCatalog;
use protocol::client::account_sign_ins::{
    AccountSignInBegun, AccountSignInEnded, AccountSignInFinish, AccountSignInPage, AccountSignInStart,
};
use protocol::client::tool_sign_ins::{SIGN_IN_WAITS, redirect};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AccountId, AccountSignInId, AgentSignIn, LoginToken};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard, RwLock};
use tool_sign_in::chatgpt::{Error, ModelError, Pending, Registration, Session};
use tool_sign_in::{Failure, RedirectUri, Returned, ToolSignIn};

use super::super::Hub;
use crate::logins::Returning;
use crate::store::later_ms;

#[async_trait]
pub(in crate::hub) trait PlanService: Send + Sync {
    async fn finish(&self, pending: Pending, returned: Returned, now: i64) -> Result<Session, Error>;
    async fn renew(&self, session: &Session, now: i64) -> Result<Session, Error>;
    async fn revoke(&self, session: &Session) -> Result<(), Error>;
    async fn models(&self, access: &LoginToken) -> Result<ModelCatalog, ModelError>;
}

#[async_trait]
impl PlanService for ToolSignIn {
    async fn finish(&self, pending: Pending, returned: Returned, now: i64) -> Result<Session, Error> {
        pending.finish(self, returned, now).await
    }

    async fn renew(&self, session: &Session, now: i64) -> Result<Session, Error> {
        session.renew(self, now).await
    }

    async fn revoke(&self, session: &Session) -> Result<(), Error> {
        session.revoke(self).await
    }

    async fn models(&self, access: &LoginToken) -> Result<ModelCatalog, ModelError> {
        tool_sign_in::chatgpt::models(self, access).await
    }
}

pub(in crate::hub) struct Plans {
    pub(super) service: Arc<dyn PlanService>,
    /// A renewal holds a read guard through saving the replacement. Shutdown takes the writer before releasing
    /// the hub lock, so another hub can't start with an already rotated refresh token.
    pub(super) renewals_stopped: RwLock<bool>,
    attempts: Mutex<HashMap<AccountSignInId, Arc<Attempt>>>,
    access: Mutex<HashMap<AccountId, Weak<AsyncMutex<()>>>>,
}

struct Attempt {
    until: i64,
    stage: AsyncMutex<Stage>,
}

enum Stage {
    Starting,
    Waiting(Box<Waiting>),
    Declined(AccountSignInStart, Option<Registration>),
    Connected(AccountId),
    Ended,
}

struct Waiting {
    asked: AccountSignInStart,
    page: AccountSignInPage,
    pending: Pending,
    returning: Option<Returning>,
}

impl Plans {
    pub(in crate::hub) fn new(service: Arc<dyn PlanService>) -> Self {
        Self { service, renewals_stopped: RwLock::new(false), attempts: Mutex::default(), access: Mutex::default() }
    }

    pub(super) async fn serial(&self, account: &AccountId) -> OwnedMutexGuard<()> {
        let gate = {
            let mut gates = self.access.lock();
            gates.retain(|_, gate| gate.strong_count() > 0);
            let slot = gates.entry(account.clone()).or_default();
            let gate = slot.upgrade().unwrap_or_default();
            *slot = Arc::downgrade(&gate);
            gate
        };
        gate.lock_owned().await
    }

    fn attempt(&self, id: &AccountSignInId, now: i64, start: bool) -> Result<Arc<Attempt>, ApiError> {
        let mut attempts = self.attempts.lock();
        attempts.retain(|_, a| a.until > now);
        if start {
            attempts.entry(id.clone()).or_insert_with(|| {
                Arc::new(Attempt { until: later_ms(now, SIGN_IN_WAITS), stage: AsyncMutex::new(Stage::Starting) })
            });
        }
        attempts.get(id).cloned().ok_or_else(ended)
    }

    fn check(&self, id: &AccountSignInId, attempt: &Arc<Attempt>, now: i64) -> Result<(), ApiError> {
        if Arc::ptr_eq(&self.attempt(id, now, false)?, attempt) { Ok(()) } else { Err(ended()) }
    }
}

fn ended() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "the sign-in ended. Start again in Agents.")
}

pub(super) fn failed(error: &Error) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, error.to_string())
}

impl Hub {
    pub(crate) fn account_sign_in_cancel(&self, id: &AccountSignInId) {
        self.plans.attempts.lock().remove(id);
    }

    pub(crate) async fn account_sign_in_start(
        &self,
        asked: AccountSignInStart,
    ) -> Result<AccountSignInBegun, ApiError> {
        let agent = asked.agent;
        if self.agent(agent)?.sign_in != Some(AgentSignIn::ChatGpt) || asked.port == 0 {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "no ChatGPT sign-in at that address for this agent"));
        }
        let attempt = self.plans.attempt(&asked.id, self.now_ms(), true)?;
        let mut stage = attempt.stage.lock().await;
        let consent = match &*stage {
            Stage::Starting => None,
            Stage::Waiting(waiting) if waiting.asked == asked => {
                return Ok(AccountSignInBegun { page: waiting.page.clone() });
            }
            Stage::Declined(previous, saved) if previous.agent == agent && previous.account == asked.account => {
                saved.as_ref()
            }
            Stage::Waiting(_) | Stage::Declined(..) | Stage::Ended | Stage::Connected(_) => return Err(ended()),
        };
        let redirect = RedirectUri::parse(&redirect(asked.port))
            .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        let hub = self.blocking(crate::store::Store::hub_id).await?;
        let host = format!(
            "urn:uuid:{}",
            uuid::Uuid::try_parse(hub.as_str()).map_err(|_| crate::error::internal("invalid hub ID"))?
        );
        let (to, session) = match asked.account.clone() {
            Some(id) => {
                let (to, session) = self.on_logins(move |logins| logins.returning_to(agent, id)).await?;
                (Some(to), session)
            }
            None => (None, None),
        };
        let (pending, page) = if let Some(saved) = consent {
            saved.request_plan(&host, redirect)
        } else if let Some(session) = session {
            session.sign_in_again(&host, redirect)
        } else {
            Pending::begin(&host, redirect, to.as_ref().map(|saved| saved.registration.clone()))
        }
        .map_err(|e| failed(&e))?;
        self.plans.check(&asked.id, &attempt, self.now_ms())?;
        let page = AccountSignInPage::new(page.as_str());
        *stage = Stage::Waiting(Box::new(Waiting { asked, pending, page: page.clone(), returning: to }));
        Ok(AccountSignInBegun { page })
    }

    pub(crate) async fn account_sign_in_finish(
        &self,
        asked: AccountSignInFinish,
    ) -> Result<AccountSignInEnded, ApiError> {
        let attempt = self.plans.attempt(&asked.id, self.now_ms(), false)?;
        let mut stage = attempt.stage.lock().await;
        let returned = Returned::of_query(asked.returned.as_str());
        match &*stage {
            Stage::Connected(id) => {
                let id = id.clone();
                let account = self.on_logins(move |logins| logins.record(&id)).await?;
                if account.held_login.is_none() {
                    return Err(ended());
                }
                return Ok(AccountSignInEnded::Connected { account });
            }
            Stage::Declined(..) => return Ok(AccountSignInEnded::Declined),
            Stage::Starting | Stage::Ended => return Err(ended()),
            Stage::Waiting(waiting) if !waiting.pending.accepts(&returned) => {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "that callback is for another sign-in"));
            }
            Stage::Waiting(_) => {}
        }
        let Stage::Waiting(waiting) = std::mem::replace(&mut *stage, Stage::Ended) else { unreachable!() };
        let Waiting { pending, asked: start, returning, .. } = *waiting;
        let result = self.plans.service.finish(pending, returned, self.now_ms()).await;
        self.plans.check(&asked.id, &attempt, self.now_ms())?;
        let session = match result {
            Ok(session) => session,
            Err(Error::NoPermission(saved)) => {
                *stage = Stage::Declined(start, Some(saved));
                return Ok(AccountSignInEnded::Declined);
            }
            Err(Error::SignIn(Failure::RefusedByPerson)) => {
                *stage = Stage::Declined(start, None);
                return Ok(AccountSignInEnded::Declined);
            }
            Err(error) => return Err(failed(&error)),
        };
        let _gate = match &returning {
            Some(to) => Some(self.plans.serial(&to.id).await),
            None => None,
        };
        let now = self.now_ms();
        self.plans.check(&asked.id, &attempt, now)?;
        let agent = start.agent;
        let observations = self.holding_observations().await;
        let change = self.on_logins(move |logins| logins.connect_plan(agent, returning.as_ref(), session, now)).await?;
        let id = change.account.id.clone();
        *stage = Stage::Connected(id.clone());
        let account = self.announce_account(change);
        observations.forget_model_lists(|key| key.account() == Some(&id)).await;
        Ok(AccountSignInEnded::Connected { account })
    }
}

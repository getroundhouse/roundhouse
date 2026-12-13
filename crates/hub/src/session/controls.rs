use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{AgentControl, Delivery};

use super::{LiveSession, LiveState};
use crate::worker_link::WorkerLink;

impl LiveState {
    /// Nothing when none is running.
    pub(super) fn run_claims(&self) -> Option<&Capabilities> {
        let run = self.agent?.run;
        self.capabilities.as_ref().filter(|reported| reported.run == run).map(|reported| &*reported.claims)
    }
}

impl LiveSession {
    /// Its run's claims, or its kind's with none running.
    pub(super) fn available_claims(&self, hub: &crate::hub::Hub) -> Option<Capabilities> {
        self.run_claims().or_else(|| hub.agent(self.agent).ok().map(|kind| kind.capabilities.clone()))
    }

    pub(super) fn run_claims(&self) -> Option<Capabilities> {
        self.state.lock().run_claims().cloned()
    }

    /// A run says its claims as it launches, so one with none said isn't asked, and with no run current, none is
    /// running.
    pub(super) fn askable(&self) -> Result<Askable, ApiError> {
        if let Some(claims) = self.run_claims() {
            return Ok(Askable::Claimed(Box::new(claims)));
        }
        if self.agent_running() {
            return Err(ApiError::new(ErrorCode::Unsupported, "the agent's run hasn't said what it can do"));
        }
        Ok(Askable::NotRunning)
    }

    pub(super) async fn control_agent(&self, link: &WorkerLink, control: Control) -> Result<Delivery, ApiError> {
        self.control_as_claimed(link, |_| control).await
    }

    /// `control` is made for the claims of the run it goes to.
    pub(super) async fn control_as_claimed(
        &self,
        link: &WorkerLink,
        control: impl FnOnce(&Capabilities) -> Control,
    ) -> Result<Delivery, ApiError> {
        match self.askable()? {
            Askable::Claimed(claims) => self.control_claimed(link, control(&claims), &claims).await,
            Askable::NotRunning => Ok(Delivery::AgentNotRunning),
        }
    }

    pub(super) async fn control_claimed(
        &self,
        link: &WorkerLink,
        control: Control,
        claims: &Capabilities,
    ) -> Result<Delivery, ApiError> {
        if !control.allowed(claims) {
            return Err(ApiError::new(ErrorCode::Unsupported, "this run does not offer that operation"));
        }
        link.call(AgentControl { session_id: self.id.clone(), control }).await
    }
}

pub(super) enum Askable {
    Claimed(Box<Capabilities>),
    NotRunning,
}

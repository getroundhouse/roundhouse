use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ObservationNotice, ReplyOutcome};
use protocol::model::Rev;

use super::handles::{Asked, Following, HangsUp, HeldList};

/// What the wire proxy does with a matched [`ClientRequest`].
pub enum WireAction {
    /// Forward unchanged to the real hub.
    Forward,
    /// Never reply (leaving the client waiting, as for in-progress UI states).
    HoldForever,
    /// Reply directly without forwarding to the real hub.
    Reply(Box<ReplyOutcome>),
}

/// Predicate and handler evaluated on incoming client requests before they reach the real hub.
pub type WireRule = Arc<dyn Fn(&ClientRequest) -> Option<WireAction> + Send + Sync>;

/// One-shot callback run when `PairingWait` reaches the wire proxy.
pub(crate) type PairingTrigger = Box<dyn FnOnce() + Send>;

/// Shared wire-level recording, gating, and fault/override configuration for a [`crate::TestHub`].
#[derive(Clone, Default)]
pub struct WireRules {
    pub asked: Asked,
    pub held_list: HeldList,
    pub held_replies: HeldList,
    pub hangs_up_reading: HangsUp,
    pub following: Following,
    /// Rewrites `HubStatus.keeps_workers = false` when simulating a hub from before worker keep-alive.
    pub older_hub_build: bool,
    /// Synthetic observation notices injected right after the matching level's `HubFrame::Listed`.
    pub post_subscribe_feed: Arc<Mutex<Vec<ObservationNotice>>>,
    /// Triggered once when `PairingWait` arrives, to pair a pre-configured device natively on the real hub.
    pub(crate) on_pairing_wait: Arc<Mutex<Option<PairingTrigger>>>,
    pub(crate) rules: Arc<Mutex<Vec<WireRule>>>,
}

impl WireRules {
    /// Appends a custom rule evaluated in insertion order before forwarding to the hub.
    pub fn add_rule(&self, rule: impl Fn(&ClientRequest) -> Option<WireAction> + Send + Sync + 'static) {
        self.rules.lock().push(Arc::new(rule));
    }

    /// Holds matching requests forever without replying.
    pub fn hold_forever(&self, matches: impl Fn(&ClientRequest) -> bool + Send + Sync + 'static) {
        self.add_rule(move |request| matches(request).then_some(WireAction::HoldForever));
    }

    /// Refuses matching requests with `error`.
    pub fn refuse(&self, matches: impl Fn(&ClientRequest) -> bool + Send + Sync + 'static, error: ApiError) {
        self.add_rule(move |request| {
            matches(request).then(|| WireAction::Reply(Box::new(ReplyOutcome::Error(error.clone()))))
        });
    }

    /// Answers matching requests using `respond`.
    pub fn respond(
        &self,
        matches: impl Fn(&ClientRequest) -> bool + Send + Sync + 'static,
        respond: impl Fn(&ClientRequest) -> Result<ClientResponse, ApiError> + Send + Sync + 'static,
    ) {
        self.add_rule(move |request| {
            if !matches(request) {
                return None;
            }
            let outcome = match respond(request) {
                Ok(response) => ReplyOutcome::Response(response),
                Err(error) => ReplyOutcome::Error(error),
            };
            Some(WireAction::Reply(Box::new(outcome)))
        });
    }

    pub(super) fn intercept(&self, request: &ClientRequest) -> WireAction {
        if matches!(request, ClientRequest::PairingWait(_))
            && let Some(trigger) = self.on_pairing_wait.lock().take()
        {
            trigger();
        }
        let rules = self.rules.lock().clone();
        for rule in rules {
            if let Some(action) = rule(request) {
                return action;
            }
        }
        WireAction::Forward
    }

    pub(super) fn feed_for(&self, level: &protocol::model::Level) -> Vec<ObservationNotice> {
        self.post_subscribe_feed
            .lock()
            .iter()
            .filter(|notice| protocol::client::HubNotice::from((*notice).clone()).level().as_ref() == Some(level))
            .cloned()
            .collect()
    }
}

/// Revision placeholder for synthetic wire-level responses (such as canned sign-in replies).
pub(crate) const SYNTHETIC_REV: Rev = Rev::new(10_000);

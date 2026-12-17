use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ReplyOutcome};

use super::handles::{Asked, Following, HangsUp, HeldList};

/// What the wire proxy does with a matched [`ClientRequest`].
pub enum WireAction {
    /// Forward unchanged to the real hub.
    Forward,
    /// Never reply (leaving the client waiting, as for in-progress UI states).
    HoldForever,
    /// Reply directly without forwarding to the real hub.
    Reply(Box<ReplyOutcome>),
    /// Forward to the real hub once the gate lets go, while later requests on the connection go on ahead of it.
    Hold(HeldList),
}

/// Predicate and handler evaluated on incoming client requests before they reach the real hub.
pub type WireRule = Arc<dyn Fn(&ClientRequest) -> Option<WireAction> + Send + Sync>;

/// Shared wire-level recording, gating, and transport fault configuration for a [`crate::TestHub`].
#[derive(Clone, Default)]
pub struct WireRules {
    pub asked: Asked,
    pub(super) mask_switches: Arc<std::sync::atomic::AtomicBool>,
    pub(super) omit_updates: Arc<std::sync::atomic::AtomicBool>,
    pub(super) omit_providers: Arc<std::sync::atomic::AtomicBool>,
    pub(super) older_tool_servers: Arc<std::sync::atomic::AtomicBool>,
    pub(super) omit_models: Arc<std::sync::atomic::AtomicBool>,
    pub held_list: HeldList,
    pub held_replies: HeldList,
    pub held_workspaces: HeldList,
    pub hangs_up_reading: HangsUp,
    pub following: Following,
    pub(crate) rules: Arc<Mutex<Vec<WireRule>>>,
    /// The gates [`WireRules::hold`] made, which the hub lets go of as it goes.
    held_requests: Arc<Mutex<Vec<HeldList>>>,
}

impl WireRules {
    /// Leave only Client 7 able to supply providers to a picker or editor.
    pub fn omit_provider_records(&self) {
        self.omit_providers.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Leave the other settings intact, so Agents can still read account defaults.
    pub fn mask_switches(&self) {
        self.mask_switches.store(true, std::sync::atomic::Ordering::Relaxed);
        self.refuse(
            |request| matches!(request, ClientRequest::HubConfigure(_)),
            ApiError::new(protocol::client::ErrorCode::Unsupported, "use HubSwitches.set"),
        );
    }

    /// Exercise the update card without either half of the Client 6 feed.
    pub fn omit_update_records(&self) {
        self.omit_updates.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// A hub whose project records include global servers.
    pub fn before_project_server_settings(&self) {
        self.older_tool_servers.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Leave only the source and revision of a discovery reply usable.
    pub fn omit_model_records(&self) {
        self.omit_models.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Appends a custom rule evaluated in insertion order before forwarding to the hub.
    pub fn add_rule(&self, rule: impl Fn(&ClientRequest) -> Option<WireAction> + Send + Sync + 'static) {
        self.rules.lock().push(Arc::new(rule));
    }

    /// Holds matching requests forever without replying.
    pub fn hold_forever(&self, matches: impl Fn(&ClientRequest) -> bool + Send + Sync + 'static) {
        self.add_rule(move |request| matches(request).then_some(WireAction::HoldForever));
    }

    /// Holds back matching requests from the real hub until the returned gate lets go of them.
    pub fn hold(&self, matches: impl Fn(&ClientRequest) -> bool + Send + Sync + 'static) -> HeldList {
        let gate = HeldList::default();
        gate.hold();
        self.held_requests.lock().push(gate.clone());
        let holding = gate.clone();
        self.add_rule(move |request| matches(request).then(|| WireAction::Hold(holding.clone())));
        gate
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

    /// Lets go of every reply, list and request held back, so nothing waits on one once the hub has gone.
    pub(crate) fn let_go_of_all(&self) {
        self.held_replies.let_go();
        self.held_workspaces.let_go();
        self.held_list.let_go();
        for gate in self.held_requests.lock().drain(..) {
            gate.let_go();
        }
    }

    pub(super) fn intercept(&self, request: &ClientRequest) -> WireAction {
        let rules = self.rules.lock().clone();
        for rule in rules {
            if let Some(action) = rule(request) {
                return action;
            }
        }
        WireAction::Forward
    }
}

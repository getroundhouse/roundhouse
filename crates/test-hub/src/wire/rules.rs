use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::hub::HubStatus;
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

type SevenRule = Arc<dyn Fn(&str) -> Option<hub::SevenAction> + Send + Sync>;

/// Shared wire-level recording, gating, and transport fault configuration for a [`crate::TestHub`].
#[derive(Clone, Default)]
pub struct WireRules {
    pub asked: Asked,
    pub(super) mask_switches: Arc<std::sync::atomic::AtomicBool>,
    pub(super) omit_providers: Arc<std::sync::atomic::AtomicBool>,
    pub(super) older_tool_servers: Arc<std::sync::atomic::AtomicBool>,
    ignores_workspace_ids: Arc<std::sync::atomic::AtomicBool>,
    pub(super) omit_models: Arc<std::sync::atomic::AtomicBool>,
    pub held_list: HeldList,
    pub held_replies: HeldList,
    pub held_workspaces: HeldList,
    pub hangs_up_reading: HangsUp,
    pub following: Following,
    pub(crate) rules: Arc<Mutex<Vec<WireRule>>>,
    seven_rules: Arc<Mutex<Vec<SevenRule>>>,
    seven_pauses: Arc<Mutex<Vec<hub::SevenPause>>>,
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
    }

    /// A hub whose project records include global servers.
    pub fn before_project_server_settings(&self) {
        self.older_tool_servers.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Goes at client protocol 8. Connections made from now on are to an early Client 7 hub, which chooses every
    /// workspace's ID itself.
    pub fn before_chosen_workspace_ids(&self) {
        self.ignores_workspace_ids.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn status_read(&self, status: HubStatus) -> HubStatus {
        let ignores = self.ignores_workspace_ids.load(std::sync::atomic::Ordering::Relaxed);
        HubStatus { takes_workspace_ids: status.takes_workspace_ids && !ignores, ..status }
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

    /// Holds matching unary Client 7 calls forever without replying.
    pub fn hold_seven(&self, method: &'static str) {
        self.seven_rules.lock().push(Arc::new(move |name| (name == method).then_some(hub::SevenAction::HoldForever)));
    }

    /// Answers matching calls as a hub from before the method does, for as long as the returned flag is set.
    pub fn omit_seven(&self, method: &'static str) -> Arc<std::sync::atomic::AtomicBool> {
        self.while_set(method, || hub::SevenAction::Unsupported)
    }

    pub fn omit_next_seven(&self, method: &'static str) {
        self.once_seven(method, || hub::SevenAction::Unsupported);
    }

    /// Answers matching calls with bytes no client can read, for as long as the returned flag is set.
    pub fn garble_seven(&self, method: &'static str) -> Arc<std::sync::atomic::AtomicBool> {
        self.while_set(method, || hub::SevenAction::Reply(vec![0xff]))
    }

    fn while_set(&self, method: &'static str, action: fn() -> hub::SevenAction) -> Arc<std::sync::atomic::AtomicBool> {
        let set = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let still = set.clone();
        self.seven_rules.lock().push(Arc::new(move |name| {
            (name == method && still.load(std::sync::atomic::Ordering::Relaxed)).then(action)
        }));
        set
    }

    /// Lets the next call run, then fails it with `Disconnected` in place of its reply.
    pub fn disconnect_after_next_seven(&self, method: &'static str) {
        self.once_seven(method, || hub::SevenAction::RunThenDisconnect);
    }

    fn once_seven(&self, method: &'static str, action: fn() -> hub::SevenAction) {
        let first = std::sync::atomic::AtomicBool::new(true);
        self.seven_rules.lock().push(Arc::new(move |name| {
            (name == method && first.swap(false, std::sync::atomic::Ordering::Relaxed)).then(action)
        }));
    }

    /// Answers matching unary Client 7 calls directly with an encoded reply. A matching subscription opens with it, at
    /// revision 0, and then follows the hub's.
    #[expect(clippy::expect_used, reason = "test helper encoding known protocol replies")]
    pub fn respond_seven(&self, method: &'static str, reply: impl rrpc::minicbor::Encode<()>) {
        let bytes = rrpc::encode(reply).expect("test reply encodes");
        self.seven_rules
            .lock()
            .push(Arc::new(move |name| (name == method).then(|| hub::SevenAction::Reply(bytes.clone()))));
    }

    /// Answers matching calls with `reply` once the returned gate lets go of them.
    #[expect(clippy::expect_used, reason = "test helper encoding a known reply")]
    pub fn hold_seven_replies(&self, method: &'static str, reply: impl rrpc::minicbor::Encode<()>) -> HeldList {
        let bytes = rrpc::encode(reply).expect("test reply encodes");
        self.pause_seven(method, move || hub::SevenAction::Reply(bytes.clone()))
    }

    /// Holds matching calls back from the hub until the returned gate lets go of them.
    pub fn hold_seven_requests(&self, method: &'static str) -> HeldList {
        self.pause_seven(method, || hub::SevenAction::Forward)
    }

    /// Holds the next matching server handler asynchronously before it applies so the real rRPC command
    /// ticket stays open without blocking the calling thread at admission.
    pub fn hold_next_seven_handler(&self, method: &'static str) -> HeldList {
        let gate = HeldList::default();
        gate.hold();
        self.held_requests.lock().push(gate.clone());
        let first = std::sync::atomic::AtomicBool::new(true);
        let holding = gate.clone();
        self.seven_pauses.lock().push(Arc::new(move |name| {
            if name != method || !first.swap(false, std::sync::atomic::Ordering::Relaxed) {
                return None;
            }
            let ticket = holding.ticket()?;
            Some(Box::pin(async move { ticket.wait().await }))
        }));
        gate
    }

    pub(crate) fn seven_pause(&self) -> hub::SevenPause {
        let pauses = self.seven_pauses.clone();
        Arc::new(move |method| pauses.lock().clone().into_iter().find_map(|rule| rule(method)))
    }

    fn pause_seven(
        &self,
        method: &'static str,
        action: impl Fn() -> hub::SevenAction + Send + Sync + 'static,
    ) -> HeldList {
        let gate = HeldList::default();
        gate.hold();
        self.held_requests.lock().push(gate.clone());
        let holding = gate.clone();
        self.seven_rules.lock().push(Arc::new(move |name| {
            if name != method {
                return None;
            }
            let ticket = holding.ticket()?;
            Some(hub::SevenAction::After(Box::pin(ticket.wait()), Box::new(action())))
        }));
        gate
    }

    pub(crate) fn intercept_seven(&self, request: &rrpc::Request) -> hub::SevenAction {
        self.asked.heard_seven(request);
        let method = request.method.name;
        let rules = self.seven_rules.lock().clone();
        for rule in rules {
            if let Some(action) = rule(method) {
                return action;
            }
        }
        hub::SevenAction::Forward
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

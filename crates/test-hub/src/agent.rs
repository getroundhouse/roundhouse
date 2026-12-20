use std::future::Future;

use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision, Request};
use protocol::capability::calls::Call;
use protocol::fixtures::events::typed_call;
use protocol::model::{ApprovalId, ToolUseId, WorkspaceId};
use protocol::worker::{AgentControl, WorkerRequest};
use test_worker::{AgentGate, AgentTurn, ScriptedAgents};

use crate::harness::TestHub;

impl TestHub {
    /// Starts a live [`TestHub`] with the in-process typed scripted agent enabled on every workspace worker.
    #[must_use]
    pub fn scripted() -> Self {
        Self::builder().scripted_agent().build()
    }

    /// Enables the in-process scripted agent on this hub's workers (idempotent) and returns its [`ScriptedAgents`]
    /// handle.
    pub fn agent(&self) -> ScriptedAgents {
        let mut slot = self.scripted.lock();
        if let Some(existing) = slot.as_ref() {
            return existing.clone();
        }
        let host = ScriptedAgents::new();
        self.registry.set_scripted_agents(Some(host.clone()));
        *slot = Some(host.clone());
        host
    }

    /// Installs the default prompt turn handler on this hub's scripted agent.
    pub fn on_prompt<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.agent().on_prompt(handler);
    }

    /// Queues a one-shot turn handler consumed ahead of [`on_prompt`](Self::on_prompt).
    pub fn queue_turn<F, Fut>(&self, handler: F)
    where
        F: Fn(AgentTurn) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.agent().queue_turn(handler);
    }

    /// Creates a new in-process [`AgentGate`].
    pub fn gate(&self) -> AgentGate {
        AgentGate::new()
    }

    /// Holds the next turn until the gate this returns opens, as an agent at work does, and has it end saying nothing.
    pub fn hold_turn(&self) -> AgentGate {
        self.hold_turn_saying(None)
    }

    /// Holds the next turn as [`hold_turn`](Self::hold_turn) does, and has it say `text` once the gate opens, which adds
    /// a reply to the transcript. A turn stopped first says nothing.
    pub fn hold_turn_then_say(&self, text: &'static str) -> AgentGate {
        self.hold_turn_saying(Some(text))
    }

    fn hold_turn_saying(&self, says: Option<&'static str>) -> AgentGate {
        let gate = self.gate();
        let opens = gate.clone();
        self.queue_turn(move |mut turn| {
            let opens = opens.clone();
            async move {
                if turn.wait(&opens).await
                    && let Some(says) = says
                {
                    turn.say(says);
                }
            }
        });
        gate
    }

    /// The decision the hub sent `workspace`'s agent for each answer the person gave, oldest first.
    pub fn decisions_sent(&self, workspace: &WorkspaceId) -> Vec<Decision> {
        let decision = |asked| match asked {
            WorkerRequest::AgentControl(AgentControl { control: Control::Decide { decision, .. }, .. }) => {
                Some(decision)
            }
            _ => None,
        };
        self.worker(workspace).asked().into_iter().filter_map(decision).collect()
    }
}

/// Makes `call` and asks the person `asks` about it, returning the call's ID and their decision, or `None` for the
/// decision if the turn is stopped first.
pub async fn ask_about_call(turn: &mut AgentTurn, call: Call, asks: Asks) -> (ToolUseId, Option<Decision>) {
    let id = ToolUseId::from(turn.next_id("toolu"));
    turn.event(typed_call(&turn.next_id("msg"), id.as_str(), call));
    let request = Request { asks, suggested: Vec::new(), always: false, why: None };
    let approval = ApprovalId::from(turn.next_id("approval"));
    let decision = turn.ask_approval(approval, Some(id.clone()), None, request).await;
    (id, decision)
}

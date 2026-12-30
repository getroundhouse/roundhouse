use std::future::Future;

use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision, Request};
use protocol::capability::calls::Call;
use protocol::fixtures::events::typed_call;
use protocol::model::{ApprovalId, ToolUseId, WorkspaceId};
use test_worker::{AgentGate, AgentTurn, ExecutionCommand, ScriptedAgents};

use crate::harness::TestHub;

impl TestHub {
    /// Starts a live [`TestHub`] whose agents say each prompt back until a test says otherwise.
    #[must_use]
    pub fn scripted() -> Self {
        Self::builder().scripted_agent().build()
    }

    /// What this hub's agents do. Those that never answer say each prompt back from now on.
    pub fn agent(&self) -> ScriptedAgents {
        self.scripted.speak();
        self.scripted.clone()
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

    /// The next turn accepts steering until Stop, then waits for the test to drop the handle before it ends.
    #[must_use]
    pub fn hold_stop(&self) -> impl Drop + use<> {
        let (finish, held) = tokio::sync::watch::channel(());
        self.queue_turn(move |mut turn| {
            let mut held = held.clone();
            async move {
                while turn.next_steer().await.is_some() {}
                let _closed = held.changed().await;
            }
        });
        finish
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
        let decision = |(_, command)| {
            let ExecutionCommand::Control(request) = command else { return None };
            let Control::Decide { decision, .. } = *request.control? else { return None };
            Some(decision)
        };
        self.worker(workspace).commanded().into_iter().filter_map(decision).collect()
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

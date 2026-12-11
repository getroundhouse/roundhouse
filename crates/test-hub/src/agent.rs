use std::future::Future;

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
}

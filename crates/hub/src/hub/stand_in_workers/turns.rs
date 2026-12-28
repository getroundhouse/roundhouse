use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::event::EventBody;
use protocol::model::SessionId;
use test_worker::{AgentTurn, ScriptedAgents};
use tokio::sync::{mpsc, oneshot};

type Step = Box<dyn FnOnce(&mut AgentTurn) + Send>;

/// The turn each chat's agent is on, which goes on until the test ends it or the hub cancels it.
#[derive(Clone, Default)]
pub(super) struct HeldTurns(Arc<Mutex<HashMap<SessionId, mpsc::UnboundedSender<Step>>>>);

impl HeldTurns {
    pub(super) fn agents(&self) -> ScriptedAgents {
        let (agents, held) = (ScriptedAgents::silent(), self.clone());
        agents.on_prompt(move |turn| held.clone().hold(turn));
        agents
    }

    async fn hold(self, mut turn: AgentTurn) {
        let (steps, mut taken) = mpsc::unbounded_channel::<Step>();
        self.0.lock().insert(turn.session_id.clone(), steps);
        loop {
            tokio::select! {
                biased;
                () = turn.wait_cancel() => return,
                step = taken.recv() => match step {
                    Some(step) => step(&mut turn),
                    // Another turn of the chat's has taken its place.
                    None => return,
                },
            }
        }
    }

    /// Waits for the chat's agent to be on a turn.
    pub(super) async fn step<T: Send + 'static>(
        &self,
        chat: &SessionId,
        step: impl FnOnce(&mut AgentTurn) -> T + Send + 'static,
    ) -> T {
        let on_one = || self.0.lock().get(chat).is_some_and(|steps| !steps.is_closed());
        waiting::task::wait("the agent to be on a turn", on_one).await;
        let steps = self.0.lock().get(chat).cloned().expect("a turn, which only this test ends");
        let (done, result) = oneshot::channel();
        let _ended = steps.send(Box::new(move |turn| drop(done.send(step(turn)))));
        result.await.expect("the hub cancelled the turn before its agent could go on")
    }

    /// The agent says how its turn ended, then that it's idle.
    pub(super) async fn end(&self, chat: &SessionId, ended: EventBody) {
        self.step(chat, |turn| turn.end_with(ended)).await;
        self.0.lock().remove(chat);
    }
}

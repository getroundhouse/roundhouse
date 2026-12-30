#![cfg(test)]
//! What an agent is told of a prompt that the person isn't shown.

use std::pin::Pin;
use std::sync::Arc;

use agents::{AgentError, AgentOutput, AgentProcess, Handoff, NotHandedOff};
use protocol::capability::{Capabilities, Claimed, Control};
use protocol::model::RunId;
use serde_json::json;
use tokio::sync::mpsc;
use waiting::task::for_signal;

use super::harness::{Chat, launching, selection};
use crate::execution::{Delivery, Launch};

/// Written out, since the worker has no other use for `async_trait`.
type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Keeps what it's handed, and refuses it.
struct Listener {
    claims: Capabilities,
    handed: mpsc::UnboundedSender<Handoff>,
    _output: mpsc::Sender<AgentOutput>,
}

impl AgentProcess for Listener {
    fn abandon(&self) {}

    fn capabilities(&self) -> Capabilities {
        self.claims.clone()
    }

    fn control<'a, 'b, 'c>(&'a self, _: &'b Control) -> Answer<'c, Result<(), AgentError>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        Box::pin(async { Err(AgentError::NoAnswer) })
    }

    fn hand_off<'a, 'b, 'c>(&'a self, handoff: &'b Handoff) -> Answer<'c, Result<(), NotHandedOff>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        self.handed.send(handoff.clone()).unwrap();
        Box::pin(async { Err(NotHandedOff::Unreadable) })
    }

    fn cli(&self) -> Option<agents::CliProcess> {
        None
    }

    fn is_gone(&self) -> bool {
        false
    }

    fn stop<'a, 'b>(&'a self) -> Answer<'b, bool>
    where
        'a: 'b,
        Self: 'b,
    {
        Box::pin(async { true })
    }
}

#[tokio::test]
async fn an_agent_is_given_a_prompts_hidden_context_only_if_it_claims_to_take_it() {
    let mut claiming = Capabilities::default();
    claiming.prompts.hidden_context = Some(Claimed {});
    for (claims, told) in [(claiming, Some("from another chat")), (Capabilities::default(), None)] {
        let chat = Chat::new(&json!([])).await;
        let (handed, mut hears) = mpsc::unbounded_channel();
        let launch = Launch::new(RunId::new(1), selection(), move |output, _, _| {
            let agent = Listener { claims, handed, _output: output };
            Box::pin(async move { Ok(Arc::new(agent) as Arc<dyn AgentProcess>) })
        });
        let mut delivery = Delivery { launch: launching(launch), ..chat.delivery("a", 1) };
        delivery.handoff.context = Some("from another chat".into());
        let sent = delivery.handoff.clone();

        chat.hub.deliver(delivery).unwrap();

        let given = for_signal("the agent to be handed the prompt", hears.recv()).await.unwrap();
        assert_eq!(given, Handoff { context: told.map(str::to_owned), ..sent });
    }
}

#![cfg(test)]
//! What a worker does to end everything it runs, whether or not its hub is there to record it.

use std::future::{poll_fn, ready};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::Poll;

use agents::testing::Stubborn;
use protocol::capability::conversation::Start;
use protocol::model::{ChatId, InteractionMode, RunId};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::executions::{
    Execution, ExecutionsClient, Intent, LaunchRequest, Opening, PromptDelivery, WorkerEvent,
};
use rrpc::{Event, ProcessedWatch};
use test_worker::ExecutionsLink;
use tokio::sync::Notify;
use waiting::task::for_signal;
use worker_execution::PreparedChat;
use worker_execution::testing::{Launches, stand_in};

use super::running::config;
use crate::{TestToolsV8, WorkerToolsV8};

/// An agent that takes no prompt and, told to exit, does once it's let go.
#[derive(Clone, Default)]
pub(super) struct Agent {
    pub(super) told: Arc<Notify>,
    pub(super) exits: Arc<Notify>,
}

impl Agent {
    pub(super) fn prepared(self) -> Arc<dyn PreparedChat> {
        Arc::new(Launches(move |request: LaunchRequest| {
            let Self { told, exits } = self.clone();
            stand_in(request.opening.run, move |output| Arc::new(Stubborn::new(output, told).exiting_on(exits)))
        }))
    }

    pub(super) async fn told_to_exit(&self) {
        for_signal("the agent to be told to exit", self.told.notified()).await;
    }
}

pub(super) fn selection() -> ModelSelection {
    ModelSelection {
        agent: protocol::model::AgentKind::Claude,
        model: protocol::model::ModelName::named("opus"),
        effort: protocol::capability::settings::Effort::Xhigh,
        speed: protocol::capability::settings::Speed::Standard,
    }
}

pub(super) fn delivery(id: &str) -> PromptDelivery {
    let start = Start::New { conversation: None };
    let (prompt, intent) = (Prompt::new(id).with_selection(selection()), Intent::Immediate);
    let opening = Opening {
        run: RunId::new(1),
        mode: protocol::fixtures::full_access(),
        interaction: InteractionMode::Typing,
        start,
    };
    PromptDelivery { id: id.into(), prompt, intent, opening, compaction: None, context: None }
}

/// Polls it once.
pub(super) async fn is_pending(mut wait: Pin<&mut impl Future>) -> bool {
    poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx).is_pending())).await
}

/// Asks the server, since a program another test starts can keep its port open for a while.
pub(super) async fn serves(tools: &TestToolsV8) -> bool {
    tools.0.serve(None).await.is_ok()
}

#[tokio::test]
async fn a_worker_with_no_hub_left_waits_for_its_agent_and_only_then_stops_its_tools() {
    let (room, agent) = (tempfile::tempdir().unwrap(), Agent::default());
    let owner = WorkerToolsV8::new(config(room.path()));
    let tools = owner.tools_for_test();
    let executions = owner.executions();
    executions.prepare("s".into(), agent.clone().prepared()).unwrap();
    let link = ExecutionsLink::to(executions.connect().chat(&"s".into(), false).unwrap());
    link.client().deliver("s".into(), delivery("a")).await.unwrap();

    let mut ending = pin!(owner.end(ready(())));

    assert!(is_pending(ending.as_mut()).await, "it didn't wait for its agent");
    agent.told_to_exit().await;
    assert!(is_pending(ending.as_mut()).await && serves(&tools).await);
    agent.exits.notify_one();
    for_signal("the worker to end what it runs", ending).await;
    assert!(!serves(&tools).await);
}

/// Events committed by the hub before each acknowledgement, across connections.
#[derive(Clone, Default)]
pub(super) struct Recorded(pub(super) Arc<parking_lot::Mutex<Vec<Event<WorkerEvent, u64>>>>);

impl Recorded {
    pub(super) async fn follow(&self, link: &ExecutionsClient, last: u64) -> ProcessedWatch {
        self.follow_chat(link, "s".into(), last).await
    }

    pub(super) async fn follow_chat(&self, link: &ExecutionsClient, chat: ChatId, last: u64) -> ProcessedWatch {
        let mut events = link.events(chat);
        if let Some(saved) = self.0.lock().last().map(Event::cursor) {
            events = events.after(saved);
        }
        let recorded = self.clone();
        let record = move |event: Event<WorkerEvent, u64>| {
            let recorded = recorded.clone();
            async move {
                if event.position > last {
                    std::future::pending::<()>().await;
                }
                recorded.0.lock().push(event);
                Ok(())
            }
        };
        events.process_with(record).watch().await.unwrap()
    }

    pub(super) async fn assert_only_initial(&self) {
        waiting::task::wait("the first event", || !self.0.lock().is_empty()).await;
        let events = self.0.lock();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].value, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    }

    pub(super) async fn ended(&self) {
        waiting::task::wait("the exit followed by idle", || {
            let events = self.0.lock();
            matches!(&events[..], [.., Event { value: WorkerEvent::RunExited { requested: true, .. }, .. }, idle]
                if idle.value == WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())))
        })
        .await;
    }
}

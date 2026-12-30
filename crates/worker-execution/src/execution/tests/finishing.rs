#![cfg(test)]
//! What a worker that's stopping for good can learn of each chat.

use std::pin::pin;
use std::sync::Arc;

use agents::AgentProcess;
use agents::testing::{Stubborn, waits};
use protocol::capability::Control;
use protocol::fixtures::allow_once;
use protocol::model::RunId;
use protocol::worker::executions::{ControlRequest, LaunchRequest, StopRequest};
use rrpc::Error;
use serde_json::json;
use test_worker::ExecutionsLink;
use tokio::sync::{Notify, mpsc};
use waiting::task::for_signal;

use super::harness::{accepted, selection, started};
use super::serving::{Hub, remaining, unread};
use super::shared_connection::{Chat, delivery};
use crate::execution::Launch;
use crate::execution::commands::EXIT_WAIT;
use crate::execution::testing::Launches;

#[tokio::test]
async fn an_execution_finishes_only_once_a_stalled_hub_has_recorded_its_whole_tail() {
    let (chat, link, mut hub) = unread().await;

    chat.execution.close();
    let mut finishing = pin!(chat.execution.recorded());
    assert!(waits(finishing.as_mut()).await);
    for_signal("the agent to exit", chat.execution.exited()).await.unwrap();
    let tail = remaining();
    let (through_gap, exit) = tail.split_at(tail.len() - 2);
    assert_eq!(hub.until("gap").await, through_gap);
    waiting::task::wait_ok_async(|| async {
        let kept = chat.kept(&link.client()).await;
        if kept == exit { Ok(()) } else { Err(kept.join(", ")) }
    })
    .await;
    assert!(waits(finishing.as_mut()).await);
    assert_eq!(hub.until("idle, ready").await, exit);
    for_signal("the final acknowledgement", finishing).await.unwrap();
}

#[tokio::test]
async fn an_agent_that_doesnt_exit_is_never_a_finished_execution() {
    for loses_its_output in [false, true] {
        let told = Arc::new(Notify::new());
        let telling = Arc::clone(&told);
        let chat = Chat::new("s", &json!([]));
        let link = ExecutionsLink::to(chat.execution.connect(Launches(move |request: LaunchRequest| {
            let telling = Arc::clone(&telling);
            Launch::new(request.opening.run, selection(), move |output, _, _| {
                let output = if loses_its_output { mpsc::channel(1).0 } else { output };
                Box::pin(async move { Ok(Arc::new(Stubborn::new(output, telling)) as Arc<dyn AgentProcess>) })
            })
        })));
        let _watch = link.client().events(chat.id.clone()).process_with(|_| async { Ok(()) }).watch().await.unwrap();
        chat.deliver(&link.client(), "a", 1).await;

        chat.execution.close();
        for_signal("the agent to be told to exit", told.notified()).await;
        assert!(waits(chat.execution.exited()).await);
        assert!(waits(chat.execution.recorded()).await);

        tokio::time::pause();
        tokio::time::advance(EXIT_WAIT).await;
        tokio::time::resume();
        let error = for_signal("the exit limit", chat.execution.exited()).await.unwrap_err();
        assert_eq!(error, "couldn't confirm that the agent exited within 30 s");
        for_signal("the final acknowledgement", chat.execution.recorded()).await.unwrap();
    }
}

#[tokio::test]
async fn a_closing_execution_settles_the_prompt_it_admitted_and_refuses_the_next() {
    let script = json!([{"on":"turn/start","actions":["hold-while unanswered", accepted("one"), started("one")]}]);
    let chat = Chat::new("s", &script);
    let answer = chat.room.path().join("unanswered");
    std::fs::write(&answer, "").unwrap();
    let link = Arc::new(ExecutionsLink::to(chat.connect().1));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    chat.deliver(&link.client(), "a", 1).await;
    let opened = ["idle, ready", "nothing outstanding", "starting, run 1 launching", "starting, run 1", "run 1 opened"];
    assert_eq!(hub.until("run 1 opened").await, opened);

    chat.execution.close();

    let next = ExecutionsLink::to(chat.connect().1);
    for hub in [link.client(), next.client()] {
        assert_eq!(chat.offer(&hub, "b", 2).await, Err(Error::Unavailable));
    }
    assert!(waits(chat.execution.exited()).await);
    assert!(waits(chat.execution.recorded()).await);
    std::fs::remove_file(&answer).unwrap();
    for_signal("the agent to exit", chat.execution.exited()).await.unwrap();
    assert!(!chat.has("pid"));
    let settled = [
        "running 1, ready, run 1",
        "a accepted",
        "terminating, run 1",
        "run 1 exited as asked mid-turn",
        "idle, ready",
    ];
    assert_eq!(hub.until("idle, ready").await, settled);
    for_signal("the final acknowledgement", chat.execution.recorded()).await.unwrap();
}

/// The hub asks each chat to stop as it archives a workspace, when the worker may be closing the chat or have closed
/// it.
#[tokio::test]
async fn a_stop_is_answered_whether_its_execution_is_closing_or_has_closed() {
    let (told, exits) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (telling, exiting) = (Arc::clone(&told), Arc::clone(&exits));
    let chat = Chat::new("s", &json!([]));
    let link = Arc::new(ExecutionsLink::to(chat.execution.connect(Launches(move |request: LaunchRequest| {
        let (telling, exiting) = (Arc::clone(&telling), Arc::clone(&exiting));
        Launch::new(request.opening.run, selection(), move |output, _, _| {
            let agent = Stubborn::new(output, telling).exiting_on(exiting);
            Box::pin(async move { Ok(Arc::new(agent) as Arc<dyn AgentProcess>) })
        })
    }))));
    let mut hub = Hub::open(&link, &chat.id, None).await;
    chat.deliver(&link.client(), "a", 1).await;

    chat.execution.close();
    for_signal("the agent to be told to exit", told.notified()).await;
    link.client().stop("s".into(), StopRequest::Work).await.unwrap();
    exits.notify_one();
    let read = hub.until("stopped").await;
    for_signal("the agent to exit", chat.execution.exited()).await.unwrap();
    link.client().stop("s".into(), StopRequest::Work).await.unwrap();

    assert_eq!(hub.until("stopped").await, ["stopped"]);
    assert_eq!(read[read.len() - 2..], ["idle, ready", "stopped"]);
}

/// Such as after its machine restarted partway through an archive.
#[tokio::test]
async fn a_chat_first_watched_on_a_closed_worker_says_it_runs_nothing_and_answers_a_stop() {
    let executions = Arc::new(crate::OpenExecutions::default());
    let connected = executions.connect();
    executions.close();
    let link = Arc::new(ExecutionsLink::to(connected.chat(&"s".into(), true).unwrap()));
    let mut hub = Hub::open(&link, &"s".into(), None).await;

    link.client().stop("s".into(), StopRequest::Work).await.unwrap();

    assert_eq!(hub.until("stopped").await, ["idle, ready", "nothing outstanding", "stopped"]);
    executions.exited().await.unwrap();
}

#[tokio::test]
async fn a_worker_that_refuses_work_still_takes_what_else_is_asked_of_every_chat() {
    let executions = Arc::new(crate::OpenExecutions::default());
    let connected = executions.connect();
    let open = |id: &str| {
        let never = |request: LaunchRequest| Launch::new(request.opening.run, selection(), |_, _, _| unreachable!());
        executions.prepare(id.into(), Arc::new(Launches(never))).unwrap();
        ExecutionsLink::to(connected.chat(&id.into(), true).unwrap())
    };
    let before = open("before");
    executions.refuse_work();
    let after = open("after");

    for (id, link) in [("before", before), ("after", after)] {
        let hub = link.client();
        let ask = |control: Control| {
            let run = RunId::new(1);
            let control = Some(Box::new(control));
            hub.control(id.into(), ControlRequest { id: "c".into(), run, launch: None, control, without_secrets: None })
        };
        assert_eq!(hub.deliver(id.into(), delivery("a", 1)).await, Err(Error::Unavailable));
        let goal = Control::SetGoal { objective: "Fix the build".into(), budget_tokens: None };
        assert_eq!(ask(goal).await, Err(Error::Unavailable));
        ask(Control::Decide { approval: "q".into(), decision: allow_once() }).await.unwrap();
        hub.stop(id.into(), StopRequest::Work).await.unwrap();
    }
    executions.close();
    executions.exited().await.unwrap();
}

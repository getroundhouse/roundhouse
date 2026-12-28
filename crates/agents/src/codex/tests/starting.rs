#![cfg(test)]
//! A start with nobody reading its output, as when the hub has stopped reading its session.
use protocol::capability::Report;
use protocol::capability::conversation::Start;
use protocol::event::EventBody;
use serde_json::json;

use super::harness::Harness;
use crate::{AgentOptions, AgentOutput, AgentProcess as _, ExecutionReport};

fn named(output: &AgentOutput) -> &'static str {
    match output {
        AgentOutput::Event { body: EventBody::AgentInit { .. }, .. } => "opened",
        AgentOutput::Event { body: EventBody::Notice { .. }, .. } => "missing",
        AgentOutput::Execution(ExecutionReport::Foreground(foreground)) if foreground.takes_input => "ready",
        AgentOutput::Report(Report::Goal { goal: None }) => "no goal",
        AgentOutput::Exited { .. } => "exited",
        AgentOutput::Event { .. }
        | AgentOutput::Execution(_)
        | AgentOutput::Delta(_)
        | AgentOutput::Retrying(_)
        | AgentOutput::Report(_) => "other",
    }
}

/// Everything said up to and including `last`.
async fn until(h: &mut Harness, last: &str) -> Vec<&'static str> {
    let mut said = Vec::new();
    while said.last() != Some(&last) {
        said.push(named(&h.next().await));
    }
    said
}

fn start(room: usize, start: Start) -> Harness {
    let rules = json!([
        {"on":"thread/goal/get","actions":[{"result":{"goal":null}}]},
        {"on":"thread/resume","actions":[{"error":{"code":-32600,"message":"no rollout found"}}]},
    ]);
    Harness::with_room_for(room, &rules, AgentOptions::default(), |spec| spec.start = start)
}

/// How much is said before `what`, so an output with only that much room is full when it comes.
async fn said_before(what: &str, opening: Start) -> usize {
    until(&mut start(1024, opening), what).await.len() - 1
}

#[tokio::test]
async fn a_start_with_no_room_to_say_it_opened_gives_back_what_can_end_its_process() {
    for waiting in [&["opened", "ready"][..], &["ready"]] {
        let new = Start::New { conversation: None };
        let room = said_before(waiting[0], new.clone()).await;
        let mut h = start(room, new);

        let agent = h.started().await;

        assert_eq!(h.rx.len(), room, "it's full, and nothing has been read");
        let stopping = tokio::spawn(async move { agent.stop().await });
        waiting::task::wait("the process to have gone", || !h.room.path().join("pid").exists()).await;
        assert_eq!(h.rx.len(), room, "it ended without what was waiting being let through");
        assert!(!stopping.is_finished(), "it isn't stopped until its exit has been told");

        let said = until(&mut h, "exited").await;
        assert_eq!(&said[room..room + waiting.len()], waiting, "what there was no room for keeps its place");
        assert_eq!(said.iter().filter(|said| **said == "opened").count(), 1, "{said:?}");
        waiting::task::for_signal("the stop to finish", stopping).await.unwrap();
    }
}

#[tokio::test]
async fn a_start_with_no_room_to_say_its_saved_thread_is_missing_goes_on_to_open_another() {
    let resume = Start::Resume { conversation: "saved".into(), history: Vec::new() };
    let room = said_before("missing", resume.clone()).await;
    let mut h = start(room, resume);
    let requests = h.room.path().join("native-requests.jsonl");
    let opening = || std::fs::read_to_string(&requests).unwrap_or_default().contains("\"method\":\"thread/start\"");

    waiting::task::wait("another thread to be asked for", opening).await;

    assert_eq!(h.rx.len(), room, "it's full, and nothing has been read");
    let said = until(&mut h, "ready").await;
    assert_eq!(said[room..room + 2], ["missing", "no goal"], "before anything the new thread brings: {said:?}");
    assert_eq!(said.iter().filter(|said| **said == "opened").count(), 1, "{said:?}");
    h.started().await.stop().await;
}

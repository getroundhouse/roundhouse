#![cfg(test)]
//! Codex's process ends without the adapter seeing it exit, since something else waited for it.
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::json;

use super::harness::Harness;
use super::script::{command, turn};
use crate::testing::Asking as _;
use crate::{AgentOutput, AgentProcess as _};

async fn rest(h: &mut Harness) -> Vec<AgentOutput> {
    let mut said = Vec::new();
    while let Some(output) = waiting::task::for_signal("the output to end", h.rx.recv()).await {
        said.push(output);
    }
    said
}

fn settles(output: &AgentOutput) -> bool {
    matches!(output, AgentOutput::Exited { .. } | AgentOutput::Event { body: EventBody::ToolCallDropped { .. }, .. })
}

#[tokio::test]
async fn an_unseen_exit_ends_the_output_and_settles_nothing() {
    let running = [turn("thread", "one", "inProgress"), command("thread", "one", "serve", false)];
    let mut h = Harness::new(
        &json!([{"on":"turn/start","actions":[{"result":{"turn":{"id":"one"}}}, running[0], running[1]]}]),
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("go")).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::Assistant { .. }, .. }) {}

    process::testing::reap(agent.pid());
    let said = rest(&mut h).await;

    assert!(!said.iter().any(settles), "{said:?}");
    assert_eq!((agent.is_gone(), agent.pid()), (true, 0));
    assert!(h.room.path().join("pid").exists(), "one that may still run keeps its record");
    assert!(!waiting::task::for_signal("Stop to answer", agent.stop()).await);
}

#[tokio::test]
async fn a_start_that_fails_with_an_unseen_exit_still_fails() {
    let mut h = Harness::new(&json!([{"on":"thread/start","actions":["account-ready"]}]));
    let asked = h.room.path().join("account-ready");
    waiting::task::wait("Codex to be asked for a thread", || asked.exists()).await;

    process::testing::reap(process::ProcessRecord::read(&h.room.path().join("pid")).unwrap().pid);

    let started = waiting::task::for_signal("the start to fail", &mut h.launch).await.unwrap();
    assert!(started.is_err());
    let said = rest(&mut h).await;
    assert!(!said.iter().any(settles), "{said:?}");
}

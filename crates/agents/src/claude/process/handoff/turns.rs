#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::approvals::{Decision, Remember};
use protocol::model::Seq;
use serde_json::json;

use super::puppet::{in_a_turn, open, prompt};
use crate::AgentError;

#[tokio::test]
async fn a_cancel_returns_only_once_the_turn_is_over() {
    let (mut cli, _) = in_a_turn().await;

    let cancelling = cli.control(Control::Cancel);
    let asked = cli.asked("interrupt", json!({"still_queued":[],"cancelled":[]})).await;
    assert_eq!(asked["cancel_queued"], true);
    let stopping = "during working, not ready";
    assert_eq!(cli.until(stopping).await, [stopping]);
    // Even an unexpected idle during an interrupt supplies no result.
    cli.say(json!({"type":"system","subtype":"session_state_changed","state":"idle"})).await;
    cli.say(json!({"type":"test/said"})).await;
    assert_eq!(cli.until("test/said").await, ["test/said"]);
    cli.agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(cli.until("b blocked").await, ["b blocked"]);
    assert!(!cancelling.is_finished());

    cli.say(json!({"type":"result","subtype":"error_during_execution","is_error":true,
        "terminal_reason":"aborted_tools","errors":[]}))
        .await;
    assert_eq!(cli.until("idle, ready").await, ["turn ended: Cancelled", "idle, ready"]);
    waiting::task::for_signal("the cancel", cancelling).await.unwrap().unwrap();

    let idle = cli.control(Control::Cancel);
    cli.asked("interrupt", json!({"still_queued":[],"cancelled":[]})).await;
    waiting::task::for_signal("a cancel with nothing running", idle).await.unwrap().unwrap();
    cli.agent.stop().await;
}

fn asks(id: &str, subagent: Option<&str>) -> serde_json::Value {
    let mut request = json!({"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":id});
    if let Some(subagent) = subagent {
        request["agent_id"] = json!(subagent);
    }
    json!({"type":"control_request","request_id":id,"request":request})
}

#[tokio::test]
async fn only_the_agents_own_approval_holds_it_up() {
    let (mut cli, _) = in_a_turn().await;
    cli.say(json!({"type":"system","subtype":"session_state_changed","state":"requires_action"})).await;
    cli.say(asks("child", Some("subagent"))).await;
    cli.say(json!({"type":"test/said"})).await;
    assert_eq!(cli.until("test/said").await, ["test/said"]);

    cli.say(asks("own", None)).await;
    let asking = "during asking, not ready";
    assert_eq!(cli.until(asking).await, [asking]);
    cli.agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(cli.until("b blocked").await, ["b blocked"]);

    let decision = Decision::Allow { remember: Remember::Once };
    cli.agent.control(&Control::Decide { approval: "own".into(), decision }).await.unwrap();

    let running = "during working, ready";
    assert_eq!(cli.until(running).await, [running]);

    cli.ends().await;
    cli.say(json!({"type":"system","subtype":"session_state_changed","state":"requires_action"})).await;
    cli.say(asks("another", Some("subagent"))).await;
    cli.say(json!({"type":"test/said"})).await;
    assert_eq!(cli.until("test/said").await, ["turn ended: Success", "idle, ready", "test/said"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_turn_the_agent_starts_by_itself_is_shown_and_can_be_steered() {
    let mut cli = open().await;
    cli.begins().await;
    assert_eq!(cli.until("begin working, ready").await, ["begin working, ready"]);
    cli.begins().await;
    let giving = cli.give(prompt("a"));
    let steer = cli.prompted("a").await;
    cli.lifecycle(&steer, "started").await;
    giving.await.unwrap().unwrap();
    cli.ends().await;

    let said = cli.until("idle, ready").await;

    assert_eq!(said, ["a accepted", "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn nothing_is_given_to_an_agent_thats_compacting() {
    let mut cli = open().await;
    let compacting = cli.control(Control::Compact { asked: Seq::new(7), keeping: None });
    let turn = cli.prompted("/compact").await;
    compacting.await.unwrap().unwrap();
    assert_eq!(cli.until("idle, not ready").await, ["idle, not ready"]);
    cli.agent.hand_off(&prompt("a")).await.unwrap();
    assert_eq!(cli.until("a blocked").await, ["a blocked"]);

    cli.takes(&turn).await;
    cli.ends().await;

    let said = cli.until("idle, ready").await;
    assert_eq!(said, ["begin working, not ready", "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn cancellation_before_init_drops_only_the_prompt_and_leaves_the_run_ready() {
    let mut cli = open().await;
    let giving = cli.give(prompt("a"));
    let uuid = cli.prompted("a").await;
    cli.say(json!({"type":"system","subtype":"session_state_changed","state":"running"})).await;
    cli.lifecycle(&uuid, "queued").await;
    giving.await.unwrap().unwrap();

    let cancelling = cli.control(Control::Cancel);
    cli.lifecycle(&uuid, "cancelled").await;
    cli.asked("interrupt", json!({"still_queued":[],"cancelled":[uuid]})).await;
    cli.say(json!({"type":"system","subtype":"session_state_changed","state":"idle"})).await;
    waiting::task::for_signal("the cancellation", cancelling).await.unwrap().unwrap();

    cli.give(prompt("b"));
    let next = cli.prompted("b").await;
    cli.takes(&next).await;
    assert_eq!(cli.until("b accepted").await, ["a blocked", "begin working, ready", "b accepted"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_refused_interrupt_restores_input_on_the_same_turn() {
    let (mut cli, _) = in_a_turn().await;

    let cancelling = cli.control(Control::Cancel);
    let request = cli.read().await;
    assert_eq!(request["request"]["subtype"], "interrupt");
    let response = json!({"subtype":"error","request_id":request["request_id"],"error":"busy"});
    cli.say(json!({"type":"control_response","response":response})).await;

    assert!(matches!(cancelling.await.unwrap(), Err(AgentError::Refused(_))));
    assert_eq!(cli.until("during working, ready").await, ["during working, not ready", "during working, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn dropping_an_unstarted_compaction_restores_readiness_without_a_result() {
    let mut cli = open().await;
    let compacting = cli.control(Control::Compact { asked: Seq::new(7), keeping: None });
    let uuid = cli.prompted("/compact").await;
    compacting.await.unwrap().unwrap();
    let cancelling = cli.control(Control::Cancel);
    cli.asked("interrupt", json!({})).await;
    cli.lifecycle(&uuid, "cancelled").await;

    waiting::task::for_signal("the cancellation", cancelling).await.unwrap().unwrap();
    assert_eq!(cli.until("idle, ready").await, ["idle, not ready", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_late_completion_doesnt_change_the_next_turn_or_its_approval() {
    let mut cli = open().await;
    let giving = cli.give(prompt("a"));
    let uuid = cli.prompted("a").await;
    cli.lifecycle(&uuid, "queued").await;
    giving.await.unwrap().unwrap();
    cli.begins().await;
    cli.ends().await;
    cli.begins().await;
    cli.say(asks("own", None)).await;
    cli.lifecycle(&uuid, "completed").await;
    cli.lifecycle(&uuid, "completed").await;
    cli.say(json!({"type":"test/said"})).await;

    assert_eq!(
        cli.until("test/said").await,
        [
            "begin working, ready",
            "turn ended: Success",
            "idle, ready",
            "begin working, ready",
            "during asking, not ready",
            "a accepted",
            "test/said",
        ]
    );
    cli.agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(cli.until("b blocked").await, ["b blocked"]);
    cli.say(json!({"type":"control_cancel_request","request_id":"own"})).await;
    cli.ends().await;
    assert_eq!(cli.until("idle, ready").await, ["during working, ready", "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_result_without_a_start_restores_readiness_without_inventing_a_start() {
    let mut cli = open().await;

    cli.say(json!({"type":"result","subtype":"error_during_execution","is_error":true,"errors":["failed"]})).await;

    assert_eq!(cli.until("idle, ready").await, ["turn ended: Error", "idle, ready"]);
    cli.agent.stop().await;
}

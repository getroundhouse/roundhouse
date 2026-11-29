//! End-to-end daemon wakeup, cancel and subagent forwarding probes against the real `agy` binary.
//! Run by hand with: `cargo test -p agents --lib real_cli -- --ignored --nocapture --test-threads=1`

#![cfg(test)]

use crate::testing::Asking;
use protocol::capability::{
    Control,
    approvals::{Asks, Decision},
    asking::QuestionAnswer,
    turns::OwnTurn,
};
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::real_cli::{
    all_text, calls_sse, cmd_call, last_part_has_fn_response, last_user_request, recv_event, scripted_gemini,
    spawn_real_agy, text_sse,
};

fn daemon_script(req: &Value) -> Vec<Value> {
    let (full, last_req, has_fn) = (all_text(req), last_user_request(req), last_part_has_fn_response(req));
    if last_req.contains("start long daemon") {
        if has_fn {
            vec![text_sse("Long daemon up.")]
        } else {
            vec![calls_sse(vec![(
                "run_command",
                json!({ "CommandLine": "sleep 30", "toolSummary": "Long daemon", "WaitMsBeforeAsync": 500, "IsDaemon": true }),
            )])]
        }
    } else if last_req.contains("hold turn") {
        vec![calls_sse(vec![cmd_call("sleep 30", "Slow fg", 10_000)])]
    } else if full.contains("short-daemon-55") {
        vec![text_sse("Short daemon exited.")]
    } else if has_fn {
        vec![text_sse("Short daemon up.")]
    } else {
        vec![calls_sse(vec![(
            "run_command",
            json!({
                "CommandLine": "perl -e 'select undef, undef, undef, 1.0' && echo short-daemon-$((50+5))",
                "toolSummary": "Short daemon",
                "WaitMsBeforeAsync": 500,
                "IsDaemon": true,
            }),
        )])]
    }
}

#[tokio::test]
#[ignore = "runs against the installed agy binary"]
async fn real_agy_daemon_wakes_between_turns_and_cancel_stops_it() {
    let room = tempfile::tempdir().unwrap();
    let server = scripted_gemini(daemon_script).await;
    let (agent, mut rx) = spawn_real_agy(room.path(), &server, super::super::claims::full_access()).await;
    while !matches!(recv_event(&mut rx).await, EventBody::AgentInit { .. }) {}

    agent.prompt(Seq::FIRST, &Prompt::new("start short daemon")).await.unwrap();
    let (mut saw_task_ended, mut results) = (false, Vec::new());
    while results.len() < 2 {
        let ev = recv_event(&mut rx).await;
        if matches!(ev, EventBody::OwnTurn(OwnTurn::TaskEnded { .. })) {
            saw_task_ended = true;
        } else if let EventBody::TurnEnded { outcome, result, .. } = ev {
            assert_eq!(outcome, TurnOutcome::Success);
            results.push(result.unwrap_or_default().trim().to_owned());
        }
    }
    while !matches!(recv_event(&mut rx).await, EventBody::AgentState { state: AgentRunState::Idle }) {}
    assert!(saw_task_ended, "exiting daemon must wake agy into OwnTurn::TaskEnded");
    assert_eq!(results, ["Short daemon up.", "Short daemon exited."]);

    agent.prompt(Seq::new(2), &Prompt::new("start long daemon")).await.unwrap();
    let mut daemon_id = None;
    loop {
        let ev = recv_event(&mut rx).await;
        if let EventBody::AgentTasks { ref tasks, .. } = ev
            && !tasks.is_empty()
        {
            daemon_id = Some(tasks[0].id.clone());
        } else if matches!(ev, EventBody::AgentState { state: AgentRunState::Idle }) {
            break;
        }
    }
    let daemon_id = daemon_id.expect("long daemon must be listed in AgentTasks");

    agent.prompt(Seq::new(3), &Prompt::new("hold turn")).await.unwrap();
    while !matches!(recv_event(&mut rx).await, EventBody::Assistant { .. }) {}
    agent.cancel().await.unwrap();
    let mut stopped_ids = Vec::new();
    loop {
        let ev = recv_event(&mut rx).await;
        if let EventBody::AgentTasks { stopped, .. } = ev {
            stopped_ids.extend(stopped);
        } else if matches!(ev, EventBody::AgentState { state: AgentRunState::Idle }) {
            break;
        }
    }
    agent.stop().await;
    assert_eq!(stopped_ids, [daemon_id], "session/cancel must stop running daemon");
}

fn subagent_script(req: &Value) -> Vec<Value> {
    let contents_str = req["contents"].to_string();
    let has_fn = last_part_has_fn_response(req);
    let is_child = contents_str.contains("Subagent task: ask and run") && !contents_str.contains("invoke_subagent");
    if is_child {
        if contents_str.contains("child-secret-77") {
            vec![text_sse("Child done: child-secret-77")]
        } else if has_fn {
            vec![calls_sse(vec![cmd_call("echo child-secret-$((70+7))", "Child shell work", 5000)])]
        } else {
            vec![calls_sse(vec![(
                "ask_question",
                json!({ "questions": [{ "question": "Proceed?", "options": ["Yes", "No"] }] }),
            )])]
        }
    } else if contents_str.contains("child-secret-77") {
        vec![text_sse("Parent heard: child-secret-77")]
    } else if has_fn {
        vec![text_sse("Delegated to subagent.")]
    } else {
        vec![calls_sse(vec![(
            "invoke_subagent",
            json!({ "TypeName": "self", "Role": "Background Helper", "Prompt": "Subagent task: ask and run" }),
        )])]
    }
}

#[tokio::test]
#[ignore = "runs against the installed agy binary"]
async fn real_agy_subagent_forwards_question_and_finishes_in_same_turn() {
    let room = tempfile::tempdir().unwrap();
    let server = scripted_gemini(subagent_script).await;
    let (agent, mut rx) = spawn_real_agy(room.path(), &server, super::super::claims::full_access()).await;
    while !matches!(recv_event(&mut rx).await, EventBody::AgentInit { .. }) {}
    agent.prompt(Seq::FIRST, &Prompt::new("delegate")).await.unwrap();

    let ask_id = loop {
        if let EventBody::ApprovalRequested { approval_id, request, .. } = recv_event(&mut rx).await
            && matches!(request.asks, Asks::Questions { .. })
        {
            break approval_id;
        }
    };
    let answer = Decision::Answer { answers: vec![QuestionAnswer { picked: vec![0], typed: None }] };
    agent.control(&Control::Decide { approval: ask_id, decision: answer }).await.unwrap();

    let reply = loop {
        if let EventBody::TurnEnded { outcome, result, .. } = recv_event(&mut rx).await {
            assert_eq!(outcome, TurnOutcome::Success);
            break result.unwrap_or_default();
        }
    };
    agent.stop().await;
    assert!(reply.contains("child-secret-77"), "parent reply missing subagent result: {reply:?}");
}

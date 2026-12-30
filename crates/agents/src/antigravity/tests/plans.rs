#![cfg(test)]
use std::path::Path;

use protocol::capability::Control;
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::PlanContext;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{ApprovalId, Seq};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::handoff::until;
use super::harness::{Harness, msg_chunk, plan_written, update};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

async fn expect_plan(h: &mut Harness, path: &Path, expected: &str) -> ApprovalId {
    loop {
        let AgentOutput::Event { body, .. } = h.next().await else { continue };
        assert!(!matches!(body, EventBody::TurnEnded { .. }), "turn ended before plan approval");
        if let EventBody::ApprovalRequested { approval_id, request, .. } = body {
            assert_eq!(request.asks, Asks::Plan { plan: expected.into(), file: Some(path.display().to_string()) });
            return approval_id;
        }
    }
}

#[tokio::test]
async fn replies_in_plan_mode_end_normally_without_a_nonempty_plan() {
    let question = update(&json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "q1", "name": "call_mcp_tool", "status": "completed",
        "args": {"ServerName": "roundhouse", "ToolName": "ask_question", "Arguments": {"questions": [{"text": "Which file?"}]}},
        "content": [{"type": "content", "content": {"type": "text", "text": r#"{"question_id":"q"}"#}}]
    }));
    let end = json!({"result": {"stopReason": "end_turn", "usage": {"inputTokens": 80, "outputTokens": 20}}});
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.md");
    let empty = plan_written(&path, "  ");
    let mut failed = plan_written(&path, "1. Update README.md");
    failed["params"]["update"]["status"] = json!("failed");
    let pause = "I’ll wait for your answer.";
    let outline = "1. Update README.md";
    let missing = "The file is empty.";
    let error = "I couldn’t save the plan.";
    let script = json!([
        {"on": "session/prompt", "at": 1, "actions": [question, msg_chunk(pause), end]},
        {"on": "session/prompt", "at": 2, "actions": [msg_chunk(outline), end]},
        {"on": "session/prompt", "at": 3, "actions": [empty, msg_chunk(missing), end]},
        {"on": "session/prompt", "at": 4, "actions": [failed, msg_chunk(error), end]}
    ]);
    let mut h = Harness::new(&script, super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;

    for (seq, prompt, expected) in [
        (Seq::FIRST, "make a plan", pause),
        (Seq::new(2), "README.md", outline),
        (Seq::new(3), "save it", missing),
        (Seq::new(4), "try again", error),
    ] {
        agent.prompt(seq, &Prompt::new(prompt)).await.unwrap();
        loop {
            let AgentOutput::Event { body, .. } = h.next().await else { continue };
            assert!(!matches!(body, EventBody::ApprovalRequested { .. }), "{body:?}");
            if let EventBody::TurnEnded { outcome, result, tokens, .. } = body {
                assert_eq!(outcome, TurnOutcome::Success);
                assert_eq!(result.as_deref(), Some(expected));
                assert_eq!(tokens.unwrap().output_tokens, 20);
                break;
            }
        }
    }
    agent.stop().await;
}

#[tokio::test]
async fn cancelling_a_plan_keeps_the_tokens_spent_planning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.md");
    let script = json!([{
        "on": "session/prompt",
        "actions": [
            plan_written(&path, "1. Update README.md"),
            msg_chunk("Please review the plan."),
            {"result": {"stopReason": "end_turn", "usage": {"inputTokens": 80, "outputTokens": 20, "thoughtTokens": 5, "cachedReadTokens": 0, "cachedWriteTokens": 0, "totalTokens": 100}}}
        ]
    }]);
    let mut h = Harness::new(&script, super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("make a plan")).await.unwrap();
    let held_id = expect_plan(&mut h, &path, "1. Update README.md").await;

    agent.cancel().await.unwrap();
    let mut resolved = false;
    let tokens = loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            if let EventBody::ApprovalResolved { approval_id, decision: None, .. } = &body
                && *approval_id == held_id
            {
                resolved = true;
            }
            if let EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, tokens, .. } = body {
                break tokens;
            }
        }
    };
    assert!(resolved);
    let usage = tokens.expect("held plan tokens should report on cancel");
    assert_eq!(usage.input_tokens, 80);
    assert_eq!(usage.output_tokens, 20);
    agent.stop().await;
}

#[tokio::test]
async fn approving_a_plan_counts_tokens_from_planning_and_implementation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.md");
    let ended = |input: u64, output: u64| json!({"result": {"stopReason": "end_turn", "usage": {"inputTokens": input, "outputTokens": output, "cachedReadTokens": 4, "cachedWriteTokens": 0}}});
    let script = json!([
        {"on": "session/prompt", "at": 1, "actions": [plan_written(&path, "1. Update README.md"), ended(80, 20)]},
        {"on": "session/prompt", "at": 2, "actions": [msg_chunk("Done."), ended(200, 30)]}
    ]);
    let mut h = Harness::new(&script, super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("make a plan")).await.unwrap();
    assert_eq!(
        until(&mut h, "during asking, not ready").await,
        ["idle, ready", "begin working, ready", "during working, not ready", "1 accepted", "during asking, not ready"]
    );
    let plan = expect_plan(&mut h, &path, "1. Update README.md").await;

    let approve = Decision::ApprovePlan { context: PlanContext::Kept };
    agent.control(&Control::Decide { approval: plan, decision: approve }).await.unwrap();

    assert_eq!(until(&mut h, "during working, ready").await, ["during working, ready"]);
    let (outcome, result, tokens) = loop {
        if let AgentOutput::Event { body: EventBody::TurnEnded { outcome, result, tokens, .. }, .. } = h.next().await {
            break (outcome, result, tokens);
        }
    };
    assert_eq!(until(&mut h, "idle, ready").await, ["idle, ready"]);
    assert_eq!((outcome, result.as_deref()), (TurnOutcome::Success, Some("Done.")));
    let tokens = tokens.expect("both prompts said what they took");
    assert_eq!((tokens.input_tokens, tokens.output_tokens, tokens.cache_read_tokens), (280, 50, 8));
    let launches: Vec<Value> = std::fs::read_to_string(h.room.path().join("native-requests.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|entry| entry.get("launch_args").is_some())
        .map(|entry| entry["launch_args"].clone())
        .collect();
    assert_eq!(launches.len(), 2);
    let plan = launches[0].as_array().unwrap();
    let full = launches[1].as_array().unwrap();
    assert_eq!(plan[..2], [json!("acp"), json!("--disable-telemetry")]);
    assert_eq!(full[..2], plan[..2]);
    assert_eq!(full[2], "--dangerously-skip-permissions");
    assert_eq!(full[3..], plan[2..]);
    let [dir, path, flag, name] = &plan[2..] else { panic!("expected the chat agent in both modes") };
    assert_eq!((dir, flag), (&json!("--add-dir"), &json!("--agent")));
    let file = Path::new(path.as_str().unwrap()).join(".agents/agents").join(format!("{}.md", name.as_str().unwrap()));
    let definition = std::fs::read_to_string(file).unwrap();
    assert!(definition.contains("ask_question"));
    assert!(!definition.contains("invoke_subagent"));
    assert!(!definition.contains("run_workflow"));
    agent.stop().await;
}

#[tokio::test]
async fn mode_switches_swap_skip_permissions_flag_stop_background_tasks_and_keep_active_turn_mode() {
    let bg_call = json!({
        "jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": "session-1", "update": {"sessionUpdate": "tool_call", "toolCallId": "bg-swap", "name": "run_command", "status": "in_progress", "args": {"CommandLine": "sleep 30", "WaitMsBeforeAsync": 500}}}
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.md");
    let script = json!([
        {"on": "session/prompt", "at": 1, "actions": [bg_call, {"result": {"stopReason": "end_turn"}}]},
        {"on": "session/prompt", "at": 2, "actions": [plan_written(&path, "1. Plan step"), msg_chunk("Ready.")]},
        {"on": "session/set_config_option", "at": 5, "actions": [{"result": {}}, {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}]}
    ]);
    let mut h = Harness::new(&script, super::super::claims::full_access(), Start::New { conversation: None });
    let agent = h.started().await;
    let first_pid = agent.pid();
    let first = agent.cli().unwrap();
    assert_eq!(first.record.pid, first_pid);
    assert!(first.record.usage().is_some());
    agent.prompt(Seq::FIRST, &Prompt::new("start bg")).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. }) {}

    let to_plan = Settings { mode: Some(super::super::claims::plan()), ..Settings::default() };
    agent.control(&Control::Change(to_plan)).await.unwrap();
    assert_ne!(agent.pid(), first_pid);
    let next = agent.cli().unwrap();
    assert_eq!(next.number, first.number + 1);
    assert_eq!(next.record.pid, agent.pid());
    assert!(next.record.usage().is_some());
    assert!(first.record.usage().is_none());
    let (mut saw_dropped, mut saw_stopped) = (false, false);
    loop {
        if let AgentOutput::Event { body, .. } = h.next().await {
            saw_dropped |=
                matches!(&body, EventBody::ToolCallDropped { tool_use_id } if tool_use_id.as_str() == "bg-swap");
            saw_stopped |=
                matches!(&body, EventBody::AgentTasks { tasks, stopped } if tasks.is_empty() && stopped.len() == 1);
            if matches!(body, EventBody::AgentMode { mode, .. } if mode.plan) {
                break;
            }
        }
    }
    assert!(saw_dropped && saw_stopped);

    agent.prompt(Seq::new(2), &Prompt::new("write plan")).await.unwrap();
    while !matches!(h.next().await, AgentOutput::Delta(_)) {}
    let mid = Settings {
        effort: Some(protocol::capability::settings::Effort::Low),
        mode: Some(super::super::claims::full_access()),
        ..Settings::default()
    };
    agent.control(&Control::Change(mid)).await.unwrap();
    expect_plan(&mut h, &path, "1. Plan step").await;
    agent.stop().await;
}

#[tokio::test]
async fn plan_artifact_written_and_edited_in_plan_mode_supplies_plan_text_and_file() {
    let dir = tempfile::tempdir().unwrap();
    let plan_path = dir.path().join("plan.md");
    std::fs::write(&plan_path, "# Plan\n\n1. Add the line `Planned.` to README.md.\n").unwrap();
    let path_str = plan_path.to_string_lossy().into_owned();
    let write_args = json!({
        "Path": path_str,
        "Content": "# Plan\n\n1. Draft.\n",
        "Overwrite": true,
        "ArtifactMetadata": {"UserFacing": true, "RequestFeedback": true, "Summary": "Plan"}
    });
    let edit_args =
        json!({"Path": path_str, "Target": "1. Draft.", "Replacement": "1. Add the line `Planned.` to README.md."});
    let script = json!([{
        "on": "session/prompt", "at": 1,
        "actions": [
            update(&json!({"sessionUpdate": "tool_call", "toolCallId": "w1", "name": "write_file", "status": "in_progress", "args": write_args})),
            update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "w1", "name": "write_file", "status": "completed", "args": write_args})),
            update(&json!({"sessionUpdate": "tool_call", "toolCallId": "e1", "name": "edit_file", "status": "in_progress", "args": edit_args})),
            update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "e1", "name": "edit_file", "status": "completed", "args": edit_args})),
            msg_chunk("I have created the implementation plan: [plan.md](file:///plan.md)."),
            {"result": {"stopReason": "end_turn"}}
        ]
    }]);
    let mut h = Harness::new(&script, super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("draft plan")).await.unwrap();

    expect_plan(&mut h, &plan_path, "# Plan\n\n1. Add the line `Planned.` to README.md.").await;
    agent.stop().await;
}

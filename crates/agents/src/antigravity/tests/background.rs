#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::approvals::{AfterDenial, Decision, Remember};
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended};
use protocol::capability::conversation::Start;
use protocol::event::{ContentBlock, EventBody, TurnOutcome};
use protocol::model::Seq;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::{Harness, update};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess, ExecutionReport, HandoffOutcome};

fn tool_event(
    session_update: &str,
    id: &str,
    name: &str,
    status: &str,
    args: &Value,
    raw_output: Option<Value>,
) -> Value {
    let mut body = json!({
        "sessionUpdate": session_update,
        "toolCallId": id,
        "name": name,
        "status": status,
        "args": args,
        "rawInput": args,
    });
    if let Some(out) = raw_output {
        body["rawOutput"] = out;
    }
    update(&body)
}

fn perm_req(rpc_id: &str, call_id: &str, cmd: &str, status: Option<&str>) -> Value {
    let mut call =
        json!({"toolCallId": call_id, "kind": "execute", "name": "run_command", "args": {"CommandLine": cmd}});
    if let Some(status) = status {
        call["status"] = json!(status);
    }
    json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "method": "session/request_permission",
        "params": {
            "sessionId": "session-1",
            "toolCall": call,
            "options": [
                {"optionId": "allow_once", "kind": "allow_once", "name": "Allow"},
                {"optionId": "reject_once", "kind": "reject_once", "name": "Reject"}
            ]
        }
    })
}

#[derive(Debug, PartialEq)]
enum Seen {
    Taken,
    Result(String, CallOutput),
    Dropped(String),
    Ended(TurnOutcome, Option<String>),
}

fn survival_script() -> Value {
    let cmd_args = json!({"CommandLine": "sleep 30", "WaitMsBeforeAsync": 500, "IsDaemon": true});
    json!([
        {
            "on": "session/prompt", "at": 1,
            "actions": [
                tool_event("tool_call", "bg-cmd", "run_command", "in_progress", &cmd_args, None),
                tool_event("tool_call_update", "bg-cmd", "run_command", "pending", &cmd_args, None),
                perm_req("perm-bg", "bg-cmd", "sleep 30", Some("pending")),
            ]
        },
        {
            "on": "", "at": 1,
            "actions": [
                tool_event("tool_call_update", "bg-cmd", "run_command", "in_progress", &cmd_args, None),
                tool_event("tool_call", "bg-sched", "schedule", "in_progress", &json!({"DurationSeconds": 5, "Prompt": "check"}), None),
                tool_event("tool_call", "bg-wf", "run_workflow", "in_progress", &json!({"Description": "fanout"}), None),
                tool_event("tool_call", "fg-read", "read_file", "in_progress", &json!({"Path": "README.md"}), None),
                {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}
            ]
        },
        {
            "on": "session/prompt", "at": 2,
            "actions": [
                tool_event("tool_call", "unstarted", "run_command", "in_progress", &json!({"CommandLine": "rm a"}), None),
                perm_req("perm-unstarted", "unstarted", "rm a", None),
            ]
        },
        {"on": "session/cancel", "actions": [{"id": 7, "jsonrpc": "2.0", "result": {"stopReason": "cancelled"}}]},
        {"on": "session/prompt", "at": 3, "actions": [{"error": {"code": -32602, "message": "provider blip"}}]},
        {
            "on": "session/prompt", "at": 4,
            "actions": [
                tool_event("tool_call_update", "bg-cmd", "run_command", "failed", &cmd_args, Some(json!({"exit_code": -1, "output": "Command was terminated by signal or canceled.\n\nCommand output:\nstart\r\n"}))),
                tool_event("tool_call_update", "bg-sched", "schedule", "completed", &json!({"DurationSeconds": 5, "Prompt": "check"}), Some(json!("Timer fired"))),
                {"result": {"stopReason": "end_turn"}}
            ]
        }
    ])
}

#[tokio::test]
async fn background_calls_survive_turn_end_and_a_refused_prompt_until_settled_or_process_exits() {
    let mut h = Harness::new(&survival_script(), super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("start bg")).await.unwrap();
    let allow = Decision::Allow { remember: Remember::Once };
    let approval = wait_for_approval(&mut h).await;
    agent.control(&Control::Decide { approval, decision: allow }).await.unwrap();
    let turn1 = collect_until_end(&mut h).await;
    assert_eq!(dropped_ids(&turn1), ["fg-read"], "only non-background in-progress call drops at turn end");

    agent.prompt(Seq::new(2), &Prompt::new("unstarted cmd")).await.unwrap();
    let unstarted_approval = wait_for_approval(&mut h).await;
    let deny_stop = Decision::Deny { words: None, then: AfterDenial::Stop, keep: None };
    agent.control(&Control::Decide { approval: unstarted_approval, decision: deny_stop }).await.unwrap();
    let turn2 = collect_until_end(&mut h).await;
    assert_eq!(dropped_ids(&turn2), ["unstarted"], "denied unstarted call drops on cancel while bg calls stay");

    agent.prompt(Seq::new(3), &Prompt::new("blip")).await.unwrap();
    loop {
        if let AgentOutput::Execution(ExecutionReport::Handoff { outcome, .. }) = h.next().await
            && matches!(outcome, HandoffOutcome::Rejected { .. })
        {
            break;
        }
    }

    agent.prompt(Seq::new(4), &Prompt::new("check results")).await.unwrap();
    let turn4 = collect_until_end(&mut h).await;
    assert_eq!(
        turn4,
        vec![
            Seen::Result(
                "bg-cmd".into(),
                CallOutput::Command(CommandOutput {
                    output: "start\r\n".into(),
                    exit_code: None,
                    ended: Ended::Stopped,
                    took_ms: None,
                    truncated: None,
                }),
            ),
            Seen::Result("bg-sched".into(), CallOutput::Words { text: "Timer fired".into() }),
            // Its transcript never records the prompt, so only the reply shows that it was taken.
            Seen::Taken,
            Seen::Ended(TurnOutcome::Success, None),
        ]
    );

    agent.stop().await;
    let mut exit_dropped = Vec::new();
    while let Some(output) = h.rx.recv().await {
        if let AgentOutput::Event { body: EventBody::ToolCallDropped { tool_use_id }, .. } = output {
            exit_dropped.push(tool_use_id.to_string());
        }
    }
    assert_eq!(exit_dropped, ["bg-wf"], "process exit drops remaining open background call");
}

async fn wait_for_approval(h: &mut Harness) -> protocol::model::ApprovalId {
    loop {
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, .. }, .. } = h.next().await {
            return approval_id;
        }
    }
}

async fn collect_until_end(h: &mut Harness) -> Vec<Seen> {
    let mut out = Vec::new();
    loop {
        let seen = match h.next().await {
            AgentOutput::Event { body, .. } => classify(body),
            AgentOutput::Execution(ExecutionReport::Handoff { outcome: HandoffOutcome::Accepted { .. }, .. }) => {
                Some(Seen::Taken)
            }
            AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Execution(_)
            | AgentOutput::Exited { .. } => None,
        };
        if let Some(seen) = seen {
            let done = matches!(seen, Seen::Ended(..));
            out.push(seen);
            if done {
                return out;
            }
        }
    }
}

fn dropped_ids(events: &[Seen]) -> Vec<&str> {
    events.iter().filter_map(|e| if let Seen::Dropped(id) = e { Some(id.as_str()) } else { None }).collect()
}

fn classify(body: EventBody) -> Option<Seen> {
    if let EventBody::AgentUser { blocks, .. } = body {
        let ContentBlock::CallResult { tool_use_id, output, .. } = blocks.into_iter().next()? else { return None };
        Some(Seen::Result(tool_use_id.to_string(), output))
    } else if let EventBody::ToolCallDropped { tool_use_id } = body {
        Some(Seen::Dropped(tool_use_id.to_string()))
    } else if let EventBody::TurnEnded { outcome, result, .. } = body {
        Some(Seen::Ended(outcome, result))
    } else {
        None
    }
}

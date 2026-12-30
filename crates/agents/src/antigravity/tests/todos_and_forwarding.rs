#![cfg(test)]
use protocol::capability::approvals::{Asks, Decision, Remember};
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::Ended;
use protocol::capability::conversation::Start;
use protocol::capability::output::TodoStatus;
use protocol::capability::{Control, Report};
use protocol::event::{AgentRunState, ContentBlock, EventBody};
use protocol::model::{ApprovalId, Seq, TaskId};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::handoff::until;
use super::harness::{Harness, msg_chunk, update};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

async fn until_idle(h: &mut Harness) -> Vec<AgentOutput> {
    let mut seen = Vec::new();
    loop {
        let out = h.next().await;
        let idle = matches!(out, AgentOutput::Event { body: EventBody::AgentState { state: AgentRunState::Idle }, .. });
        seen.push(out);
        if idle {
            return seen;
        }
    }
}

async fn next_approval(h: &mut Harness, wanted: impl Fn(&Asks) -> bool) -> ApprovalId {
    loop {
        let output = h.next().await;
        assert!(!matches!(output, AgentOutput::Execution(_)), "a child changed the parent's activity: {output:?}");
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, request, .. }, .. } = output
            && wanted(&request.asks)
        {
            return approval_id;
        }
    }
}

fn steps_and_daemon_cancel_script() -> Value {
    let steps_args = json!({ "steps": [{ "title": "Run server", "status": "in_progress" }] });
    let child_steps = json!({ "steps": [{ "title": "Child step", "status": "pending" }] });
    let daemon_args = json!({ "CommandLine": "sleep 30", "toolSummary": "Dev server", "IsDaemon": true });
    json!([
        {
            "on": "session/prompt", "at": 1,
            "actions": [
                update(&json!({"sessionUpdate": "tool_call", "toolCallId": "step-1", "name": "update_steps", "status": "in_progress", "args": steps_args})),
                update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "step-1", "name": "update_steps", "status": "completed", "args": steps_args})),
                update(&json!({"sessionUpdate": "tool_call", "toolCallId": "child-1:step-2", "name": "update_steps", "status": "in_progress", "args": child_steps})),
                update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "child-1:step-2", "name": "update_steps", "status": "completed", "args": child_steps})),
                update(&json!({"sessionUpdate": "tool_call", "toolCallId": "daemon-1", "name": "run_command", "status": "in_progress", "kind": "execute", "args": daemon_args})),
                msg_chunk("Server up."),
                {"result": {"stopReason": "end_turn"}}
            ]
        },
        {"on": "session/prompt", "at": 2, "actions": []},
        {
            "on": "session/cancel",
            "actions": [
                update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "daemon-1", "name": "run_command", "status": "failed"})),
                {"id": 7, "jsonrpc": "2.0", "result": {"stopReason": "cancelled"}}
            ]
        }
    ])
}

#[tokio::test]
async fn update_steps_reports_parent_todos_and_cancel_stops_listed_daemon() {
    let mut h = Harness::new(
        &steps_and_daemon_cancel_script(),
        super::super::claims::full_access(),
        Start::New { conversation: None },
    );
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("start")).await.unwrap();

    let turn1 = until_idle(&mut h).await;
    let todos: Vec<_> = turn1
        .iter()
        .filter_map(|o| if let AgentOutput::Report(Report::Todos(list)) = o { Some(list) } else { None })
        .collect();
    assert_eq!(todos.len(), 1, "only parent update_steps should report todos");
    assert_eq!((todos[0].items[0].text.as_str(), todos[0].items[0].status), ("Run server", TodoStatus::InProgress));
    assert!(turn1.iter().any(|o| matches!(
        o,
        AgentOutput::Event { body: EventBody::AgentTasks { tasks, .. }, .. }
            if tasks.len() == 1 && tasks[0].id == TaskId::from("daemon-1")
    )));

    agent.prompt(Seq::new(2), &Prompt::new("wait")).await.unwrap();
    let _ = h.request("session/prompt").await;
    agent.cancel().await.unwrap();

    let turn2 = until_idle(&mut h).await;
    agent.stop().await;
    assert!(turn2.iter().any(|o| matches!(
        o,
        AgentOutput::Event { body: EventBody::AgentUser { blocks, .. }, .. }
            if matches!(blocks.first(), Some(ContentBlock::CallResult { tool_use_id, output: CallOutput::Command(cmd), .. }) if tool_use_id.as_str() == "daemon-1" && cmd.ended == Ended::Stopped)
    )));
    assert!(turn2.iter().any(|o| matches!(
        o,
        AgentOutput::Event { body: EventBody::AgentTasks { stopped, .. }, .. } if stopped == &[TaskId::from("daemon-1")]
    )));
}

fn subagent_forwarding_script() -> Value {
    let cmd_args = json!({"CommandLine": "echo child", "toolSummary": "Child cmd"});
    json!([
        {
            "on": "session/prompt", "at": 1,
            "actions": [
                msg_chunk("Delegating."),
                update(&json!({"sessionUpdate": "tool_call", "toolCallId": "child-1:call-1", "name": "run_command", "kind": "execute", "status": "pending", "args": cmd_args})),
                {
                    "jsonrpc": "2.0", "id": "sub-perm", "method": "session/request_permission",
                    "params": {
                        "sessionId": "session-1",
                        "toolCall": {"toolCallId": "child-1:call-1", "name": "run_command", "kind": "execute", "status": "pending", "args": cmd_args},
                        "options": [
                            {"optionId": "allow", "kind": "allow_once", "name": "Allow"},
                            {"optionId": "deny", "kind": "reject_once", "name": "Deny"}
                        ]
                    }
                }
            ]
        },
        {
            "on": "", "at": 1,
            "actions": [
                update(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "child-1:call-1", "name": "run_command", "status": "completed", "rawOutput": {"exit_code": 0, "output": "child\n"}})),
                {
                    "jsonrpc": "2.0", "id": "sub-ask", "method": "elicitation/create",
                    "params": {
                        "sessionId": "session-1",
                        "toolCallId": "child-1:ask-1",
                        "mode": "form",
                        "message": "The agent has a question.",
                        "requestedSchema": {
                            "type": "object",
                            "properties": {
                                "q1": {"type": "string", "title": "Pick one?", "oneOf": [{"const": "1", "title": "Yes"}, {"const": "2", "title": "No"}]}
                            }
                        }
                    }
                }
            ]
        },
        {
            "on": "", "at": 2,
            "actions": [
                msg_chunk("Child done."),
                {"id": 6, "jsonrpc": "2.0", "result": {"stopReason": "end_turn"}}
            ]
        }
    ])
}

#[tokio::test]
async fn forwarded_subagent_permission_and_question_route_answers_back() {
    let mut h =
        Harness::new(&subagent_forwarding_script(), super::super::claims::plan(), Start::New { conversation: None });
    let agent = h.started().await;
    agent.prompt(Seq::FIRST, &Prompt::new("delegate")).await.unwrap();

    assert_eq!(until(&mut h, "begin working, ready").await, ["idle, ready", "begin working, ready"]);
    let perm_id = next_approval(&mut h, |asks| matches!(asks, Asks::Call { .. })).await;
    let allow = Decision::Allow { remember: Remember::Once };
    agent.control(&Control::Decide { approval: perm_id, decision: allow }).await.unwrap();

    let ask_id = next_approval(&mut h, |asks| matches!(asks, Asks::Questions { .. })).await;
    let answer = Decision::Answer { answers: vec![QuestionAnswer { picked: vec![0], typed: None }] };
    agent.control(&Control::Decide { approval: ask_id, decision: answer }).await.unwrap();

    let events = until_idle(&mut h).await;
    assert!(events.iter().any(|out| matches!(
        out, AgentOutput::Event { body: EventBody::TurnEnded { result: Some(reply), .. }, .. } if reply == "Child done."
    )));
    agent.stop().await;

    let replies = std::fs::read_to_string(h.room.path().join("native-requests.jsonl")).unwrap();
    assert!(replies.contains(r#""optionId":"allow""#), "{replies}");
    assert!(replies.contains(r#""q1":"1""#), "{replies}");
}

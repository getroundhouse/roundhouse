#![cfg(test)]

use protocol::capability::approvals::Asks;
use protocol::client::ApiError;
use protocol::model::SessionId;
use serde_json::Value;
use test_hub::events::{mcp, mcp_said};
use test_hub::{AgentTurn, TestHub};

/// Another client starts a turn whose agent asks these in order, waiting for each answer.
pub(crate) fn ask_in_chat<const N: usize>(hub: &TestHub, chat: &SessionId, requests: [Asks; N]) {
    hub.queue_turn(move |mut turn| {
        let requests = requests.clone();
        async move {
            for asks in requests {
                let approval = protocol::fixtures::approval_request(&turn.next_id("approval"), asks);
                if turn.ask_approval(approval.approval_id, None, None, approval.request).await.is_none() {
                    return;
                }
            }
        }
    });
    hub.connect("test").unwrap().session_prompt(chat, "Ask me", None).unwrap();
}

/// Shows the tool call and its answer in the transcript, including a refusal.
pub(crate) async fn call_in_chat(turn: &AgentTurn, tool: &str, args: Value) -> Result<Value, ApiError> {
    let id = turn.next_id("toolu");
    turn.event(mcp(&turn.next_id("msg"), &id, "roundhouse", tool, args.clone()));
    let result = turn.call_tool_as(&id, tool, args).await;
    let text = result.as_ref().map_or_else(|error| error.message.clone(), Value::to_string);
    turn.event(mcp_said(&id, &text, result.is_err()));
    result
}

use protocol::capability::calls::call::{MessageSubagent, StopSubagent, WaitForSubagents};
use protocol::capability::calls::{Call, CallOutput};
use protocol::model::ToolUseId;
use serde::Deserialize;
use serde_json::Value;

use super::native::Status;
use crate::codex::running::Shared;
use crate::codex::state::ThreadId;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Collaboration {
    pub(super) id: ToolUseId,
    pub(super) status: Status,
    tool: Tool,
    receiver_thread_ids: Vec<ThreadId>,
    prompt: Option<String>,
    agents_states: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Tool {
    Wait,
    SendInput,
    SendMessage,
    FollowupTask,
    CloseAgent,
    InterruptAgent,
    #[serde(other)]
    Other,
}

impl Collaboration {
    pub(super) fn call(&self, shared: &Shared, value: &Value) -> Call {
        // Each subagent is named by its thread, so a call names it whether or not the adapter heard it start.
        let root = shared.state.lock().thread.clone();
        let subagent = |thread: &ThreadId| (Some(thread) != root.as_ref()).then(|| thread.subagent());
        let targets: Option<Vec<_>> = self.receiver_thread_ids.iter().map(subagent).collect();
        if let Some(targets) = targets {
            match (&self.tool, targets.as_slice()) {
                (Tool::Wait, _) => {
                    return Call::WaitForSubagents(WaitForSubagents { subagents: targets, timeout_ms: None });
                }
                (Tool::SendInput | Tool::SendMessage | Tool::FollowupTask, [target]) => {
                    if let Some(message) = &self.prompt {
                        return Call::MessageSubagent(MessageSubagent {
                            subagent: target.clone(),
                            message: message.clone(),
                        });
                    }
                }
                (Tool::CloseAgent | Tool::InterruptAgent, [target]) => {
                    return Call::StopSubagent(StopSubagent { subagent: target.clone() });
                }
                _ => {}
            }
        }
        // Some target the root's thread, which isn't a subagent to link to.
        Call::Other { tool: value["tool"].as_str().unwrap_or("collaboration").into(), input: value.clone() }
    }

    pub(super) fn output(&self) -> CallOutput {
        CallOutput::Words { text: self.agents_states.to_string() }
    }
}

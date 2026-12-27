use super::{ApprovalRequest, approval_request};
use crate::attachment::{Attachment, MediaType};
use crate::capability::approvals::Asks;
use crate::capability::calls::call::{Command, Runs, StartSubagent};
use crate::capability::calls::output::{CommandOutput, Ended};
use crate::capability::calls::{Call, CallOutput};
use crate::event::{About, ContentBlock, Denied, EventBody};

pub fn typed_call(id: &str, call: Call) -> ContentBlock {
    ContentBlock::Call { id: id.into(), call }
}

/// A command that runs `command`, for a test to set what it's about and wrap in [`Call::Command`].
pub fn typed_command(command: &str) -> Command {
    Command {
        command: command.into(),
        cwd: None,
        description: None,
        timeout_ms: None,
        runs: Runs::Waits,
        parts: Vec::new(),
        unsandboxed: None,
    }
}

/// A call to start a subagent on `prompt`, for a test to set what it's about and wrap in [`Call::Subagent`].
pub fn typed_subagent(prompt: &str) -> StartSubagent {
    StartSubagent {
        persona: None,
        description: None,
        prompt: prompt.into(),
        model: None,
        effort: None,
        runs: Runs::Waits,
        resumes: None,
    }
}

pub fn typed_result(id: &str, output: CallOutput, is_error: bool) -> ContentBlock {
    ContentBlock::CallResult { tool_use_id: id.into(), output, is_error, denied: None, images: Vec::new() }
}

/// `text` is what the agent was told, and `said` what the person said, if anything.
pub fn typed_denied(id: &str, text: &str, said: Option<&str>) -> ContentBlock {
    let output = CallOutput::Words { text: text.into() };
    let denied = Some(Denied { said: said.map(str::to_string) });
    ContentBlock::CallResult { tool_use_id: id.into(), output, is_error: true, denied, images: Vec::new() }
}

pub fn command_output(printed: &str, exit_code: Option<i32>, ended: Ended) -> CallOutput {
    CallOutput::Command(CommandOutput { output: printed.into(), exit_code, ended, took_ms: None, truncated: None })
}

/// `id` is the approval's, and `call_id` the call's.
pub fn typed_request(id: &str, call_id: &str, call: Call) -> EventBody {
    ApprovalRequest { about: About::Call(call_id.into()), ..approval_request(id, Asks::Call { call }) }.into()
}

pub fn image(id: &str) -> Attachment {
    Attachment { id: id.into(), name: format!("{id}.png"), media_type: MediaType::Png, size_bytes: 1 }
}

/// # Panics
///
/// If `block` isn't a result, since only a result has images that came back.
pub fn with_images(mut block: ContentBlock, images: Vec<Attachment>) -> ContentBlock {
    match &mut block {
        ContentBlock::CallResult { images: kept, .. } => *kept = images,
        ContentBlock::Text { .. }
        | ContentBlock::Thinking { .. }
        | ContentBlock::Call { .. }
        | ContentBlock::Image { .. }
        | ContentBlock::Unknown => panic!("only a result has images that came back: {block:?}"),
    }
    block
}

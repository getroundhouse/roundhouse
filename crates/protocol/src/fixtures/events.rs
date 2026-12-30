//! Events as the hub would record them from Claude.

use serde_json::Value;

use crate::attachment::Attachment;
use crate::capability::calls::call::{
    Command, Edit, LineRange, Monitor, Read, Replace, Replaces, Runs, StartSubagent, Write,
};
use crate::capability::calls::output::{Ended, FileOutcome, Lines, McpContent};
use crate::capability::calls::{Call, CallOutput};
use crate::event::{
    AgentTask, ContentBlock, EventBody, FileChange, LinkedImage, TaskKind, TaskOutcome, TokenUsage, TurnOutcome,
};
use crate::fixtures;
use crate::model::{MessageId, ModelName, Seq, SubagentId, ToolUseId};
use crate::prompt::{Prompt, PromptFrom};

pub fn user_prompt(text: &str) -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text), from: PromptFrom::Person }
}

/// `then` is what the agent did and, once the turn has ended, its end.
pub fn first_turn(prompt: EventBody, then: impl IntoIterator<Item = EventBody>) -> Vec<EventBody> {
    let mut events = Vec::new();
    start_turn(&mut events, prompt);
    events.extend(then);
    events
}

/// Ends as [`finished_turn`] makes one that took three seconds and a cent. Returns the prompt's `seq`.
pub fn turn(events: &mut Vec<EventBody>, prompt: EventBody, did: impl IntoIterator<Item = EventBody>) -> Seq {
    turn_ending_with(events, prompt, did, finished_turn(3, 0.01))
}

pub fn turn_ending_with(
    events: &mut Vec<EventBody>,
    prompt: EventBody,
    did: impl IntoIterator<Item = EventBody>,
    end: EventBody,
) -> Seq {
    let asked = start_turn(events, prompt);
    events.extend(did);
    events.push(end);
    asked
}

/// Returns the `seq` of `asked`.
pub fn start_turn(events: &mut Vec<EventBody>, asked: EventBody) -> Seq {
    assert!(
        matches!(asked, EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. }),
        "a turn starts with a prompt or an ask to compact, not {asked:?}",
    );
    let at = next_seq(events);
    events.extend([asked, taken(at)]);
    at
}

pub fn next_seq(events: &[EventBody]) -> Seq {
    Seq::new(u64::try_from(events.len()).unwrap_or(u64::MAX) + 1)
}

pub fn taken(prompt: Seq) -> EventBody {
    EventBody::PromptTaken { prompt }
}

pub fn text(message: &str, text: &str) -> EventBody {
    text_pointing(message, text, Vec::new())
}

pub fn text_pointing(message: &str, text: &str, images: Vec<LinkedImage>) -> EventBody {
    from_the_agent(message, ContentBlock::Text { text: text.to_string(), images, skipped_images: Vec::new() })
}

pub fn typed_call(message: &str, id: &str, call: Call) -> EventBody {
    from_the_agent(message, fixtures::typed_call(id, call))
}

pub fn typed_result(id: &str, output: CallOutput, is_error: bool) -> EventBody {
    sent_back(fixtures::typed_result(id, output, is_error))
}

pub fn command(message: &str, id: &str, command: &str, described: Option<&str>) -> EventBody {
    let command = Command { description: described.map(str::to_string), ..fixtures::typed_command(command) };
    typed_call(message, id, Call::Command(command))
}

pub fn in_background(message: &str, id: &str, command: &str, described: &str) -> EventBody {
    let command = Command {
        description: Some(described.to_string()),
        runs: Runs::Background,
        ..fixtures::typed_command(command)
    };
    typed_call(message, id, Call::Command(command))
}

pub fn monitor(message: &str, id: &str, command: &str, described: &str, timeout_ms: Option<u64>) -> EventBody {
    let monitor = Monitor { command: command.into(), description: Some(described.into()), timeout_ms };
    typed_call(message, id, Call::Monitor(monitor))
}

pub fn subagent(message: &str, id: &str, persona: &str, described: &str, prompt: &str, runs: Runs) -> EventBody {
    let start = StartSubagent {
        persona: Some(persona.into()),
        description: Some(described.into()),
        runs,
        ..fixtures::typed_subagent(prompt)
    };
    typed_call(message, id, Call::Subagent(start))
}

pub fn mcp(message: &str, id: &str, server: &str, tool: &str, input: Value) -> EventBody {
    typed_call(message, id, Call::Mcp { server: server.into(), tool: tool.into(), input })
}

pub fn read(message: &str, id: &str, path: &str) -> EventBody {
    typed_call(message, id, Call::Read(Read { path: path.into(), lines: None, pages: None }))
}

pub fn read_lines(message: &str, id: &str, path: &str, first: u32, count: u32) -> EventBody {
    let lines = Some(LineRange { first, count: Some(count) });
    typed_call(message, id, Call::Read(Read { path: path.into(), lines, pages: None }))
}

pub fn write(message: &str, id: &str, path: &str, content: &str) -> EventBody {
    typed_call(message, id, Call::Write(Write { path: path.into(), content: content.into() }))
}

pub fn edit(message: &str, id: &str, path: &str, old: &str, new: &str) -> EventBody {
    let replace = Replace { old: old.into(), new: new.into(), replaces: Replaces::One };
    typed_call(message, id, Call::Edit(Edit { path: path.into(), edits: vec![replace] }))
}

pub fn thought(message: &str, text: &str) -> EventBody {
    from_the_agent(message, ContentBlock::Thinking { form: None, text: text.to_string() })
}

/// The advisor's result, from the agent in the call's message, since the API runs the advisor.
pub fn advised(message: &str, id: &str, text: &str) -> EventBody {
    from_the_agent(message, fixtures::typed_result(id, words(text), false))
}

pub fn advised_encrypted(message: &str, id: &str) -> EventBody {
    from_the_agent(message, fixtures::typed_result(id, CallOutput::Encrypted, false))
}

pub fn advice_failed(message: &str, id: &str, text: &str) -> EventBody {
    from_the_agent(message, fixtures::typed_result(id, words(text), true))
}

fn from_the_agent(message: &str, block: ContentBlock) -> EventBody {
    EventBody::Assistant {
        message_id: Some(MessageId::from(message)),
        subagent: None,
        model: Some("claude-opus-5-5".to_string()),
        blocks: vec![block],
        first_index: None,
    }
}

pub fn printed(id: &str, text: &str) -> EventBody {
    typed_result(id, fixtures::command_output(text, None, Ended::Exited), false)
}

pub fn exited(id: &str, text: &str, code: i32) -> EventBody {
    typed_result(id, fixtures::command_output(text, Some(code), Ended::Exited), true)
}

/// Every line between newlines is one, so a blank last line is read too.
pub fn read_back(id: &str, first: u32, text: &str) -> EventBody {
    let lines = text.split('\n').map(str::to_string).collect();
    typed_result(id, CallOutput::Lines(Lines { first, lines, total: None }), false)
}

pub fn changed(id: &str, path: &str, change: FileChange) -> EventBody {
    let file = FileOutcome { path: path.into(), change: Some(change), moved_to: None, diagnostics: Vec::new() };
    typed_result(id, CallOutput::Changed { files: vec![file] }, false)
}

pub fn launched(id: &str) -> EventBody {
    typed_result(id, CallOutput::Backgrounded { task: None }, false)
}

pub fn reported(id: &str, report: &str) -> EventBody {
    typed_result(id, CallOutput::Report { report: report.into() }, false)
}

pub fn mcp_said(id: &str, text: &str, is_error: bool) -> EventBody {
    let content = if text.is_empty() { Vec::new() } else { vec![McpContent::Text { text: text.into() }] };
    typed_result(id, CallOutput::Mcp { content, summary: None, structured: None }, is_error)
}

/// A change its agent said nothing of, as Claude's CLI does for one too long to carry.
pub fn updated(id: &str, path: &str) -> EventBody {
    let file = FileOutcome { path: path.into(), change: None, moved_to: None, diagnostics: Vec::new() };
    typed_result(id, CallOutput::Changed { files: vec![file] }, false)
}

pub fn said(id: &str, text: &str) -> EventBody {
    typed_result(id, words(text), false)
}

pub fn failed(id: &str, text: &str) -> EventBody {
    typed_result(id, words(text), true)
}

pub fn denied(id: &str, text: &str, said: Option<&str>) -> EventBody {
    sent_back(fixtures::typed_denied(id, text, said))
}

pub fn images(id: &str, images: Vec<Attachment>) -> EventBody {
    sent_back(fixtures::with_images(fixtures::typed_result(id, words(""), false), images))
}

fn words(text: &str) -> CallOutput {
    CallOutput::Words { text: text.to_string() }
}

fn sent_back(block: ContentBlock) -> EventBody {
    EventBody::AgentUser { subagent: None, blocks: vec![block] }
}

/// Mostly read from the cache, as a turn that reads around a repository is.
pub fn finished_turn(seconds: u64, cost_usd: f64) -> EventBody {
    let tokens =
        TokenUsage { input_tokens: 6, output_tokens: 1_840, cache_read_tokens: 412_377, cache_write_tokens: 9_615 };
    EventBody::TurnEnded {
        outcome: TurnOutcome::Success,
        result: None,
        errors: Vec::new(),
        duration_ms: Some(seconds * 1_000),
        cost_usd: Some(cost_usd),
        num_turns: None,
        started_at_ms: None,
        models: vec![ModelName::named("claude-opus-5-5")],
        tokens: Some(tokens),
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: false,
        reply: None,
    }
}

pub fn replied(reply: &str, seconds: u64, cost_usd: f64) -> EventBody {
    let mut ended = finished_turn(seconds, cost_usd);
    if let EventBody::TurnEnded { result, .. } = &mut ended {
        *result = Some(reply.to_string());
    }
    ended
}

pub fn within(parent: &str, mut event: EventBody) -> EventBody {
    if let EventBody::Assistant { subagent, .. } | EventBody::AgentUser { subagent, .. } = &mut event {
        *subagent = Some(SubagentId::from(parent));
    }
    event
}

pub fn on(model: &str, mut event: EventBody) -> EventBody {
    if let EventBody::Assistant { model: from, .. } = &mut event {
        *from = Some(model.to_string());
    }
    event
}

pub fn subagent_started(call: &str, kind: &str, description: &str, prompt: &str) -> EventBody {
    EventBody::SubagentStarted {
        call: call.into(),
        subagent: None,
        kind: Some(kind.into()),
        description: Some(description.into()),
        prompt: Some(prompt.into()),
        in_background: true,
    }
}

pub fn task(kind: TaskKind, call: &str, description: &str) -> AgentTask {
    AgentTask {
        description: Some(description.to_string()),
        call: Some(ToolUseId::from(call)),
        ..AgentTask::new(format!("task-{call}"), kind)
    }
}

pub fn undescribed(call: &str, command: &str) -> AgentTask {
    AgentTask { description: None, command: Some(command.to_string()), ..task(TaskKind::Command, call, "") }
}

pub fn part_of(parent: &str, task: AgentTask) -> AgentTask {
    AgentTask { part_of: Some(SubagentId::from(parent)), ..task }
}

pub fn subagents_listed(subagents: &[(&str, &str)]) -> EventBody {
    let tasks = subagents.iter().map(|(call, description)| task(TaskKind::Subagent, call, description));
    EventBody::AgentTasks { tasks: tasks.collect(), stopped: Vec::new() }
}

pub fn subagent_context(call: &str, tokens: u64) -> EventBody {
    EventBody::SubagentContext { subagent: call.into(), tokens }
}

pub fn subagent_ended(call: &str, report: &str, tokens: u64) -> EventBody {
    let (outcome, report) = (TaskOutcome::Finished, Some(report.into()));
    EventBody::SubagentEnded { subagent: call.into(), outcome, report, context_tokens: Some(tokens) }
}

use std::collections::HashMap;
use std::io::Write;

use client_core::calls::{Recorded, Returned, first_line};
use client_core::follows::Subject;
use client_core::records::Snapshot;
use client_core::tool_servers::ToolServerNames;
use protocol::attachment::Attachment;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::asking::Question;
use protocol::capability::turns::{GoalAction, OwnTurn};
use protocol::event::{
    AgentTask, CompactionOutcome, ContentBlock, Denied, EventBody, SessionEvent, TaskOutcome, TurnOutcome,
};
use protocol::model::{ApprovalId, MessageId, Seq, SessionId, SubagentId, TaskId, ToolUseId};
use protocol::prompt::PromptFrom;
use protocol::tail::{DeltaChange, StreamDelta, Tail};

use super::turns::{named, own_turn, request_failed};

/// How much of a tool's result to show. The full text stays in the log.
const RESULT_PREVIEW_LINES: usize = 6;

#[derive(Default)]
pub(crate) struct Printer {
    /// How much of each block is printed, so a tail that replaces what's held, as when following starts again, and
    /// then the finished block, only print what's new.
    pub(super) printed: HashMap<(MessageId, u32), usize>,
    pub(super) mid_line: bool,
    /// The background list last printed, so a list that says the same isn't printed again. The agent lists a monitor's
    /// task twice, since it only learns it's a monitor after the first list.
    pub(super) background: Option<String>,
    pub(super) subagents: HashMap<SubagentId, String>,
    pub(crate) records: Snapshot,
    pub(super) servers: ToolServerNames,
    pub(super) asked: HashMap<ApprovalId, Vec<Question>>,
}

impl Printer {
    pub(crate) fn naming(records: Snapshot, session: &SessionId) -> Self {
        Self { servers: records.tool_server_names(session), records, ..Self::default() }
    }

    pub(super) fn turn_ended(
        &mut self,
        seq: Seq,
        outcome: TurnOutcome,
        duration_ms: Option<u64>,
        cost: Option<f64>,
        errors: &[String],
    ) {
        let what = match outcome {
            TurnOutcome::Success => "turn finished",
            TurnOutcome::Cancelled => "turn cancelled",
            TurnOutcome::Error => "turn failed",
            TurnOutcome::Unknown => "turn ended",
        };
        let duration =
            duration_ms.map_or_default(|ms| format!(" in {:.1}s", std::time::Duration::from_millis(ms).as_secs_f64()));
        let cost = cost.map_or_default(|cost| format!(", ${cost:.4}"));
        self.line(seq, &format!("{what}{duration}{cost}"));
        for error in errors {
            self.line(seq, &format!("  {error}"));
        }
    }

    pub(super) fn prompt(&mut self, seq: Seq, from: &PromptFrom, text: &str, attachments: &[Attachment]) {
        self.line(seq, &prompted(&self.records, from, text, attachments));
    }

    pub(super) fn ready(&mut self, seq: Seq, model: Option<&str>, mode: Option<ApprovalMode>, cwd: Option<&str>) {
        let mode = mode.map_or("?", crate::modes::mode_name);
        let (model, cwd) = (model.unwrap_or("?"), cwd.unwrap_or("?"));
        self.line(seq, &format!("agent ready: model {model}, permissions {mode}, in {cwd}"));
    }

    #[expect(clippy::too_many_lines, reason = "a flat match, with one short arm for each kind of event")]
    pub(crate) fn event(&mut self, event: &SessionEvent) {
        match &event.body {
            EventBody::UserPrompt { prompt, from, .. } => self.prompt(event.seq, from, &prompt.text, &prompt.files),
            EventBody::AgentStarted { pid, resumed, build, previous_build, .. } => {
                self.line(event.seq, &started(*pid, *resumed, build.as_deref(), previous_build.as_deref()));
            }
            EventBody::AgentInit { model, mode, cwd, .. } => {
                self.ready(event.seq, model.as_deref(), *mode, cwd.as_deref());
            }
            EventBody::Assistant { message_id, blocks, first_index, .. } => {
                for (position, block) in blocks.iter().enumerate() {
                    match (block, self.streamed(message_id.as_ref(), *first_index, position)) {
                        (ContentBlock::Text { text, .. }, Some(printed)) => self.rest(text, printed),
                        _ => self.block(event, block),
                    }
                }
            }
            EventBody::AgentUser { blocks, .. } => {
                for block in blocks {
                    self.block(event, block);
                }
            }
            EventBody::TurnEnded { outcome, duration_ms, cost_usd, errors, .. } => {
                // Whatever was still streaming, such as when the turn was cancelled, won't finish.
                self.printed.clear();
                self.turn_ended(event.seq, *outcome, *duration_ms, *cost_usd, errors);
            }
            EventBody::ApprovalRequested { .. } => self.approval_requested(event),
            EventBody::ApprovalResolved { .. } => self.approval_resolved(event),
            EventBody::AgentExited { .. } => self.exited(event),
            EventBody::Notice { level, message, .. } => self.line(event.seq, &format!("{level:?}: {message}")),
            EventBody::RequestFailed { failure, again, .. } => self.line(event.seq, &request_failed(failure, *again)),
            EventBody::AgentMode { mode } => {
                self.line(event.seq, &format!("approval mode: {}", crate::modes::mode_name(*mode)));
            }
            EventBody::AgentTasks { tasks, stopped } => self.background(event.seq, tasks, stopped),
            EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) => self.line(event.seq, &own_turn(ended, &self.servers)),
            EventBody::SubagentStarted { description, .. } => {
                if let Some(subagent) = event.body.subagent_started() {
                    self.subagent(event.seq, description.as_deref(), &subagent);
                }
            }
            EventBody::SubagentEnded { subagent, outcome, .. } => self.subagent_ended(event.seq, subagent, *outcome),
            EventBody::PromptDropped { prompt } => {
                self.line(event.seq, &format!("the agent stopped before taking what was asked at {prompt}"));
            }
            EventBody::ToolCallDropped { .. } => self.line(event.seq, "the agent went on without a call's result"),
            EventBody::CompactionAsked { keeping, .. } => self.line(event.seq, &asked_to_compact(keeping.as_deref())),
            EventBody::AgentCompacting { written_chars } => self.line(event.seq, &compacting(*written_chars)),
            EventBody::AgentCompacted { outcome, .. } => self.line(event.seq, &compacted(outcome)),
            EventBody::GoalMet(goal) => self.line(event.seq, &format!("Goal met — {}", goal.objective)),
            EventBody::GoalBlocked { goal, .. } => self.line(event.seq, &format!("Goal blocked — {}", goal.objective)),
            EventBody::GoalResolved { resolution, .. } => match resolution.action {
                GoalAction::Resumed => self.line(event.seq, "Goal resumed"),
                GoalAction::Cleared => self.line(event.seq, "Goal cleared"),
                GoalAction::Unknown => {}
            },
            EventBody::ModelRerouted(route) => {
                self.line(
                    event.seq,
                    &format!("Request rerouted from {} to {}", route.from.as_str(), route.to.as_str()),
                );
            }
            EventBody::CacheExpired { idle_ms, written_tokens, .. } => {
                self.line(event.seq, &cache_expired(*idle_ms, *written_tokens));
            }
            EventBody::ConversationStarted { device } => {
                self.line(event.seq, &format!("conversation mode turned on, on {}", device.name));
            }
            EventBody::OwnTurn(_)
            | EventBody::PromptTaken { .. }
            | EventBody::AgentState { .. }
            | EventBody::AgentLimits { .. }
            | EventBody::SubagentContext { .. }
            | EventBody::TaskChanged { .. }
            | EventBody::AgentOther { .. }
            | EventBody::Unknown => {}
        }
    }

    pub(super) fn exited(&mut self, event: &SessionEvent) {
        let EventBody::AgentExited { reason, code, signal, stderr_tail } = &event.body else { return };
        self.line(event.seq, &format!("agent exited: {reason:?}, code {code:?}, signal {signal:?}"));
        for line in stderr_tail {
            self.line(event.seq, &format!("  {line}"));
        }
    }

    pub(super) fn subagent(&mut self, seq: Seq, description: Option<&str>, subagent: &SubagentId) {
        let what = description.unwrap_or(subagent.as_str());
        self.line(seq, &format!("started a subagent: {what}"));
        self.subagents.insert(subagent.clone(), what.to_string());
    }

    pub(super) fn subagent_ended(&mut self, seq: Seq, subagent: &SubagentId, outcome: TaskOutcome) {
        let ended = self.ending(subagent, outcome);
        self.line(seq, &ended);
    }

    pub(super) fn ending(&mut self, subagent: &SubagentId, outcome: TaskOutcome) -> String {
        let what = self.subagents.remove(subagent).unwrap_or_else(|| subagent.as_str().to_string());
        format!("a subagent {}: {what}", how_it_ended(outcome))
    }

    pub(super) fn background(&mut self, seq: Seq, tasks: &[AgentTask], stopped: &[TaskId]) {
        if let Some(running) = self.newly_running(tasks) {
            self.line(seq, &running);
        }
        if !stopped.is_empty() {
            let stopped: Vec<&str> = stopped.iter().map(TaskId::as_str).collect();
            self.line(seq, &format!("  stopped: {}", stopped.join(", ")));
        }
    }

    /// `None` when it says what the last one did.
    pub(super) fn newly_running(&mut self, tasks: &[AgentTask]) -> Option<String> {
        let what: Vec<String> = tasks.iter().map(|task| named(task, &self.servers)).collect();
        let running = if what.is_empty() { "nothing".to_string() } else { what.join(", ") };
        let line = format!("running in the background: {running}");
        (self.background.as_ref() != Some(&line)).then(|| self.background.insert(line).clone())
    }

    pub(super) fn tool(&self, caller: &SessionId, id: &ToolUseId, call: Recorded<'_>) -> String {
        if let Some((subject, action)) = call.directed(None) {
            let title = format!("{} {}", action.title(), subject.with_link(&self.records));
            let text = call.input().get("text").and_then(serde_json::Value::as_str);
            return about(&title, text.map(|text| first_line(text).to_string()));
        }
        let Some(subject) = self.records.starts(caller).and_then(|starts| starts.get(id)) else {
            return called(call);
        };
        let title = format!("Started {}", subject.with_link(&self.records));
        let prompt = call.input().get("prompt").and_then(serde_json::Value::as_str);
        about(&title, prompt.map(|text| first_line(text).to_string()))
    }

    fn block(&mut self, event: &SessionEvent, block: &ContentBlock) {
        let seq = event.seq;
        match block {
            ContentBlock::Text { text, .. } => self.line(seq, text),
            ContentBlock::Thinking { text } if !text.is_empty() => {
                self.line(seq, &format!("(thinking) {}", first_line(text)));
            }
            ContentBlock::Call { id, .. } => {
                if let Some(call) = Recorded::of(block) {
                    let line = self.tool(&event.session_id, id, call);
                    self.line(seq, &format!("tool {line}"));
                }
            }
            ContentBlock::CallResult { .. } => {
                if let Some(returned) = Returned::of(block) {
                    for line in came_back(&returned) {
                        self.line(seq, &line);
                    }
                }
            }
            ContentBlock::Thinking { .. } | ContentBlock::Image { .. } | ContentBlock::Unknown => {}
        }
    }

    pub(super) fn streamed(
        &mut self,
        message: Option<&MessageId>,
        first_index: Option<u32>,
        position: usize,
    ) -> Option<usize> {
        let index = first_index?.checked_add(u32::try_from(position).ok()?)?;
        self.printed.remove(&(message?.clone(), index))
    }

    pub(super) fn rest(&mut self, text: &str, printed: usize) {
        if let Some(rest) = text.get(printed..).filter(|rest| !rest.is_empty()) {
            self.mid_line = true;
            print!("{rest}");
        }
        self.end_line();
    }

    pub(crate) fn delta(&mut self, delta: &StreamDelta) {
        if let DeltaChange::Text { index, text } = &delta.change {
            *self.printed.entry((delta.message_id.clone(), *index)).or_default() += text.len();
            self.mid_line = true;
            print!("{text}");
            std::io::stdout().flush().ok();
        }
    }

    pub(crate) fn tail(&mut self, tail: &Tail) {
        for message in &tail.messages {
            for block in &message.blocks {
                if block.kind != protocol::tail::BlockKind::Text {
                    continue;
                }
                let printed = self.printed.entry((message.message_id.clone(), block.index)).or_default();
                let Some(new) = block.text.get(*printed..).filter(|new| !new.is_empty()) else { continue };
                *printed = block.text.len();
                self.mid_line = true;
                print!("{new}");
            }
        }
        std::io::stdout().flush().ok();
    }

    pub(super) fn end_line(&mut self) {
        if std::mem::take(&mut self.mid_line) {
            println!();
        }
    }

    pub(super) fn line(&mut self, seq: Seq, text: &str) {
        self.end_line();
        println!("[{seq}] {text}");
    }
}

pub(super) fn denial(denied: &Denied) -> String {
    denied
        .said
        .as_deref()
        .map_or_else(|| "tool denied".to_string(), |said| format!("tool denied: {}", first_line(said)))
}

pub(super) fn called(call: Recorded<'_>) -> String {
    let Recorded::Typed(typed) = call;
    let name = client_core::calls::typed::title(typed);
    about(&name, call.summary())
}

pub(super) fn came_back(returned: &Returned<'_>) -> Vec<String> {
    if returned.encrypted {
        return vec!["tool result: encrypted, for the model alone".to_string()];
    }
    if let Some(denied) = returned.denied {
        return vec![denial(denied)];
    }
    let failure = returned.failure();
    let (label, text) = match &failure {
        None if returned.in_the_background() => {
            ("tool result, went on in the background".to_string(), returned.text.as_ref())
        }
        None => ("tool result".to_string(), returned.text.as_ref()),
        Some(failure) if failure.ended.is_none() => ("tool error".to_string(), failure.output),
        Some(failure) => (format!("tool error, {}", failure.label().to_lowercase()), failure.output),
    };
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.first().copied().unwrap_or("");
    let images = match returned.images.len() {
        0 => String::new(),
        1 => "[1 image]".to_string(),
        n => format!("[{n} images]"),
    };
    let said = [first, images.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    let mut printed = vec![if said.is_empty() { label } else { format!("{label}: {said}") }];
    printed.extend(lines.iter().skip(1).take(RESULT_PREVIEW_LINES - 1).map(|line| format!("  {line}")));
    if lines.len() > RESULT_PREVIEW_LINES {
        printed.push(format!("  ... {} more lines", lines.len() - RESULT_PREVIEW_LINES));
    }
    printed
}

pub(super) fn about(name: &str, summary: Option<String>) -> String {
    summary.map_or_else(|| name.to_string(), |summary| format!("{name}: {summary}"))
}

pub(super) fn started(pid: u32, resumed: bool, build: Option<&str>, previous_build: Option<&str>) -> String {
    let how = if resumed { "resumed" } else { "started" };
    match build.zip(previous_build) {
        Some((build, from)) => format!("agent {how}, pid {pid}, Roundhouse chat worker updated from {from} to {build}"),
        None => format!("agent {how}, pid {pid}"),
    }
}

fn asked_to_compact(keeping: Option<&str>) -> String {
    keeping.map_or_else(|| "asked to compact".to_string(), |keeping| format!("asked to compact, keeping: {keeping}"))
}

fn compacting(written_chars: Option<u64>) -> String {
    let written = written_chars.map_or_default(|written| format!(", {written} characters written"));
    format!("compacting the conversation{written}")
}

fn cache_expired(idle_ms: u64, written_tokens: u64) -> String {
    let idle_min = idle_ms / 60_000;
    format!("the cache had expired after {idle_min} min idle, so {written_tokens} tokens were written to it again")
}

fn compacted(outcome: &CompactionOutcome) -> String {
    match outcome {
        CompactionOutcome::Compacted { before_tokens: Some(before), after_tokens: Some(after), .. } => {
            format!("compacted the conversation from {before} tokens to {after}")
        }
        CompactionOutcome::Compacted { .. } | CompactionOutcome::Unknown => "compacted the conversation".to_string(),
        CompactionOutcome::Failed { error: Some(error) } => format!("couldn't compact the conversation: {error}"),
        CompactionOutcome::Failed { error: None } => "couldn't compact the conversation".to_string(),
    }
}

pub(super) fn how_it_ended(outcome: TaskOutcome) -> &'static str {
    match outcome {
        TaskOutcome::Finished => "finished",
        TaskOutcome::Failed => "failed",
        TaskOutcome::Stopped => "stopped",
        TaskOutcome::Unknown => "ended",
    }
}

pub(super) fn prompted(records: &Snapshot, from: &PromptFrom, text: &str, attachments: &[Attachment]) -> String {
    let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
    let carried = if names.is_empty() { String::new() } else { format!(" [attached: {}]", names.join(", ")) };
    let chat = |id: &SessionId| format!("chat {}", Subject::Chat(id.clone()).with_link(records));
    let who = match from {
        PromptFrom::Person => "you".to_string(),
        PromptFrom::ProposalResponse { by: Some(id), .. } => format!("hub, with a response from {}", chat(id)),
        PromptFrom::ProposalResponse { by: None, .. } => "hub, with your response".to_string(),
        // In the app's words, which name what happened, rather than in what the hub told the agent.
        PromptFrom::Follow { news, .. } if let Some(words) = client_core::follows::words(news) => {
            return format!("hub: {}{carried}", words.with_link(records));
        }
        PromptFrom::Session { session } => chat(session),
        PromptFrom::Follow { .. } | PromptFrom::Unknown => "hub".to_string(),
    };
    format!("{who}: {text}{carried}")
}

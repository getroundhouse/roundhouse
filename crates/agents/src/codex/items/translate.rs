use protocol::attachment::NewAttachment;
use protocol::capability::calls::call::{Command, Runs, Sleep};
use protocol::capability::calls::output::{CommandOutput, Ended, McpContent};
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{CompactedBy, CompactionOutcome, ContentBlock, Denied, EventBody};
use protocol::model::{Seq, ToolUseId};
use serde_json::Value;

use super::native::{Item, Status};
use super::{images, patches};
use crate::codex::running::Shared;
use crate::codex::state::Terminal;
use crate::codex::streaming::Kind;
use crate::codex::{streaming, tasks};
use crate::sent_images::{self, Taken};
use crate::{AgentError, AgentOutput, browser_summary};

pub(in crate::codex) struct Reader<'a> {
    pub(in crate::codex) shared: &'a Shared,
    pub(in crate::codex) scope: &'a crate::codex::subagents::Scope,
}

impl Reader<'_> {
    pub(in crate::codex) async fn item(&self, params: &Value, completed: bool, raw: String) -> Result<(), AgentError> {
        let value = &params["item"];
        let item: Item = serde_json::from_value(value.clone())?;
        if !completed && item.starts_work() {
            let changed = self.shared.state.lock().work(self.scope.parent.as_ref()).show_running(value["id"].as_str());
            if changed {
                tasks::publish(self.shared).await;
            }
        }
        match item {
            Item::UserMessage {} => self.user_message(completed, params, raw).await,
            Item::AgentMessage { id, text } => self.reply(id, text, params, completed, raw).await,
            Item::Plan { id, text } => self.plan(id, text, params, completed, raw).await,
            Item::Reasoning { id, summary } => {
                self.message(id, summary.join("\n\n"), Kind::Thinking, completed, raw).await;
            }
            Item::CommandExecution(command) => self.command_item(command, completed, raw).await,
            Item::SubAgentActivity(activity) => {
                crate::codex::subagents::activity(self.shared, self.scope, activity, raw).await;
            }
            Item::CollabAgentToolCall(collaboration) => {
                let call = collaboration.call(self.shared, value);
                let output = collaboration.output();
                self.tool(collaboration.id.to_string(), call, output, collaboration.status, completed, raw).await;
            }
            Item::FileChange { id, changes, status } => {
                let (call, output) = patches::patch(changes);
                self.tool(id, call, output, status, completed, raw).await;
            }
            Item::McpToolCall { id, server, tool: name, arguments, status, result, error } => {
                let call = Call::Mcp { server: server.into(), tool: name, input: arguments };
                let (output, taken) = match error {
                    Some(error) => (CallOutput::Words { text: error.to_string() }, Vec::new()),
                    None => mcp_result(&result.unwrap_or_default()),
                };
                let output = browser_summary::lifted(&call, output);
                let raw = without_images(raw, &taken);
                let images = taken.into_iter().map(|taken| taken.kept).collect();
                self.tool_with(id, call, (output, images), status, completed, raw).await;
            }
            Item::ImageView { id, path } => self.looked(id, path, completed, raw).await,
            Item::ImageGeneration(made) => self.made(made, completed, raw).await,
            Item::Sleep { id, duration_ms } => {
                // It says nothing as it ends but that it has waited.
                let output = CallOutput::Words { text: String::new() };
                self.tool(id, Call::Sleep(Sleep { duration_ms }), output, Status::Completed, completed, raw).await;
            }
            Item::WebSearch(searched) => self.searched(searched, completed, raw).await,
            // A subagent's says nothing of the agent's context, so it's kept as it is.
            Item::ContextCompaction { started_at_ms, completed_at_ms } if self.scope.parent.is_none() => {
                let took_ms = completed_at_ms.zip(started_at_ms).map(|(ended, began)| ended.saturating_sub(began));
                self.compacted(completed, took_ms, raw).await;
            }
            Item::ContextCompaction { .. } | Item::Unknown => self.other(value, raw).await,
        }
        Ok(())
    }

    async fn user_message(&self, completed: bool, params: &Value, raw: String) {
        if !completed {
            return;
        }
        if self.shared.state.lock().is_current_turn(self.scope.parent.as_ref(), params) {
            streaming::discard(self.shared, self.scope).await;
        }
        if self.scope.parent.is_some() {
            return;
        }
        let pending = self.shared.state.lock().untaken.pop_front();
        if let Some(pending) = pending {
            // Codex echoes the whole prompt. Keeping that line would copy the file into the hub's log.
            let raw = (!pending.may_inline_text).then_some(raw);
            self.shared.run.event(EventBody::PromptTaken { prompt: pending.seq }, raw).await;
        }
    }

    async fn other(&self, value: &Value, raw: String) {
        let kind = value["type"].as_str().unwrap_or("item").into();
        let subagent = self.scope.parent.clone();
        self.shared.run.event(EventBody::AgentOther { kind, subagent }, Some(raw)).await;
    }

    async fn compacted(&self, completed: bool, took_ms: Option<u64>, raw: String) {
        let asked = completed.then(|| self.answered_compaction()).flatten();
        self.shared.run.event(compaction(completed, took_ms, asked), Some(raw)).await;
    }

    fn answered_compaction(&self) -> Option<Seq> {
        let mut state = self.shared.state.lock();
        let asked = state.compaction.as_mut().filter(|asked| asked.turn.is_some() && !asked.answered)?;
        asked.answered = true;
        Some(asked.asked)
    }

    async fn plan(&self, id: String, text: String, params: &Value, completed: bool, raw: String) {
        if completed && self.scope.parent.is_none() {
            let mut state = self.shared.state.lock();
            if state.is_current_turn(None, params) {
                state.usage.answered();
                state.plan = Some(text.clone());
            }
        }
        self.message(id, text, Kind::Text, completed, raw).await;
    }

    async fn reply(&self, id: String, text: String, params: &Value, completed: bool, raw: String) {
        if completed {
            let mut state = self.shared.state.lock();
            if let Some(parent) = &self.scope.parent {
                if let Some(run) = state.subagents.runs.get_mut(parent)
                    && !run.ended
                {
                    run.reply = Some(text.clone());
                }
            } else {
                state.usage.answered();
                state.reply = Some(text.clone());
                state.reply_id = (params["item"]["phase"] != "commentary"
                    && !text.trim().is_empty()
                    && state.is_current_turn(None, params))
                .then(|| id.as_str().into());
            }
        }
        let kind = if !completed
            && params["item"]["phase"] == "final_answer"
            && self.shared.state.lock().is_current_turn(self.scope.parent.as_ref(), params)
        {
            Kind::FinalAnswer
        } else {
            Kind::Text
        };
        self.message(id, text, kind, completed, raw).await;
    }

    async fn command_item(&self, command: super::native::CommandExecution, completed: bool, raw: String) {
        let super::native::CommandExecution { id, command, cwd, process_id, output, exit_code, duration_ms, status } =
            command;
        let id: ToolUseId = id.into();
        if completed {
            let output = CallOutput::Command(CommandOutput {
                output: output.unwrap_or_default(),
                exit_code,
                ended: Ended::Exited,
                took_ms: duration_ms,
                truncated: None,
            });
            self.settled(id, output, Vec::new(), status, raw).await;
            return;
        }
        let parts = crate::command_parts::of(&command);
        let call = Call::Command(Command {
            command,
            cwd: Some(cwd),
            description: None,
            timeout_ms: None,
            runs: Runs::Waits,
            parts,
            unsandboxed: None,
        });
        if let Some(process) = process_id {
            let mut state = self.shared.state.lock();
            state.work(self.scope.parent.as_ref()).terminals.insert(id.clone(), Terminal::Started(process));
        }
        self.started(id, call, raw).await;
    }

    async fn message(&self, id: String, text: String, kind: Kind, completed: bool, raw: String) {
        if completed {
            self.shared.state.lock().work(self.scope.parent.as_ref()).writing.retain(|(open, _)| open.as_str() != id);
            let block = if kind == Kind::Thinking {
                ContentBlock::Thinking { text }
            } else {
                ContentBlock::Text { text, images: Vec::new() }
            };
            self.shared
                .run
                .event(
                    EventBody::Assistant {
                        message_id: Some(id.into()),
                        subagent: self.scope.parent.clone(),
                        model: self.scope.model.clone(),
                        blocks: vec![block],
                        first_index: Some(0),
                    },
                    Some(raw),
                )
                .await;
        } else {
            streaming::write(self.shared, self.scope, id.into(), kind, None).await;
        }
    }

    async fn looked(&self, id: String, path: String, completed: bool, raw: String) {
        if completed {
            let kept = images::looked_at(&path).await;
            self.settled(id.into(), kept.output, kept.images, Status::Completed, raw).await;
        } else {
            self.started(id.into(), images::look(path), raw).await;
        }
    }

    async fn made(&self, made: images::Made, completed: bool, raw: String) {
        if completed {
            let (id, ended) = (made.id.clone(), made.ended());
            let kept = made.kept().await;
            self.settled(id.into(), kept.output, kept.images, ended, raw).await;
        } else {
            self.started(made.id.clone().into(), made.call(), raw).await;
        }
    }

    /// A search's start is held, since it says nothing of what it searches for.
    async fn searched(&self, search: super::web::Searched, completed: bool, raw: String) {
        let id: ToolUseId = search.id.clone().into();
        let started = {
            let mut state = self.shared.state.lock();
            let held = &mut state.work(self.scope.parent.as_ref()).searches;
            if !completed {
                held.insert(id, raw);
                return;
            }
            held.remove(&id)
        };
        // A search whose start this process didn't read, as when the adapter started again mid-search, has its call
        // recorded with the line that completed it.
        self.started(id.clone(), search.call(), started.unwrap_or_else(|| raw.clone())).await;
        self.settled(id, search.output(), Vec::new(), Status::Completed, raw).await;
    }

    async fn tool(&self, id: String, call: Call, output: CallOutput, status: Status, completed: bool, raw: String) {
        self.tool_with(id, call, (output, Vec::new()), status, completed, raw).await;
    }

    /// With the images what came back holds, kept as the session's attachments.
    async fn tool_with(
        &self,
        id: String,
        call: Call,
        (output, images): (CallOutput, Vec<NewAttachment>),
        status: Status,
        completed: bool,
        raw: String,
    ) {
        if completed {
            self.settled(id.into(), output, images, status, raw).await;
        } else {
            self.started(id.into(), call, raw).await;
        }
    }

    async fn started(&self, id: ToolUseId, call: Call, raw: String) {
        self.shared.state.lock().work(self.scope.parent.as_ref()).calls.insert(id.clone(), call.clone());
        self.shared
            .run
            .event(
                EventBody::Assistant {
                    message_id: Some(id.to_string().into()),
                    subagent: self.scope.parent.clone(),
                    model: self.scope.model.clone(),
                    blocks: vec![ContentBlock::Call { id, call }],
                    first_index: None,
                },
                Some(raw),
            )
            .await;
    }

    async fn settled(
        &self,
        id: ToolUseId,
        mut output: CallOutput,
        images: Vec<NewAttachment>,
        status: Status,
        raw: String,
    ) {
        let background = {
            let mut state = self.shared.state.lock();
            let work = state.work(self.scope.parent.as_ref());
            work.terminals.remove(&id);
            let background = work.background.remove(&id).is_some();
            let this_turn = work.calls.remove(&id).is_some();
            if !this_turn && !background {
                // A duplicate result, or a cancelled call the adapter already settled.
                return;
            }
            // Codex reports a stopped command as failed. An earlier turn's command can exit during this cancel too.
            if this_turn
                && self.scope.parent.is_none()
                && state.cancelling
                && matches!(status, Status::Failed)
                && let CallOutput::Command(command) = &mut output
            {
                command.ended = Ended::Stopped;
            }
            background
        };
        let denied = matches!(status, Status::Declined).then_some(Denied { said: None });
        let body = EventBody::AgentUser {
            subagent: self.scope.parent.clone(),
            blocks: vec![ContentBlock::CallResult {
                tool_use_id: id,
                output,
                is_error: !matches!(status, Status::Completed),
                denied,
                images: Vec::new(),
            }],
        };
        self.shared.run.emit(AgentOutput::Event { body, raw: Some(raw), attachments: images }).await;
        if background {
            tasks::changed(self.shared).await;
        }
    }
}

/// Codex says nothing of the tokens before or after, or the summary.
fn compaction(completed: bool, took_ms: Option<u64>, asked: Option<Seq>) -> EventBody {
    if !completed {
        return EventBody::AgentCompacting { written_chars: None };
    }
    let by = if asked.is_some() { CompactedBy::Asked } else { CompactedBy::Agent };
    let outcome = CompactionOutcome::Compacted { by, before_tokens: None, after_tokens: None, took_ms, summary: None };
    EventBody::AgentCompacted { asked, keeping: None, outcome }
}

/// An image is kept as an attachment, which the result names where the image was, so a client draws it in its place.
pub(super) fn mcp_result(result: &Value) -> (CallOutput, Vec<Taken>) {
    let mut taken = Vec::new();
    let content = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|block| {
            if let Some(text) = block["text"].as_str() {
                McpContent::Text { text: text.into() }
            } else if let Some(image) = image(block) {
                let content = McpContent::Image { image: image.kept.attachment.clone() };
                taken.push(image);
                content
            } else {
                McpContent::Unknown
            }
        })
        .collect();
    // A null one is none, which is how it reads back.
    let structured = result.get("structuredContent").filter(|value| !value.is_null()).cloned();
    (CallOutput::Mcp { content, summary: None, structured }, taken)
}

/// As MCP gives one, in base64 with its media type, which isn't trusted, since its bytes say what it is.
fn image(block: &Value) -> Option<Taken> {
    if block["type"] != "image" {
        return None;
    }
    sent_images::taken(block["data"].as_str()?)
}

/// The line is kept without the images' bytes, each in its place as the attachment it's kept as.
fn without_images(raw: String, taken: &[Taken]) -> String {
    if taken.is_empty() {
        return raw;
    }
    match serde_json::from_str::<Value>(&raw) {
        Ok(line) => sent_images::without(&line, taken),
        Err(_) => raw,
    }
}

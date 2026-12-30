use std::collections::HashMap;

use calls::OpenCalls;
use compaction::Compactions;
use own_turns::OwnTurns;
use pending::PendingCalls;
use prompt::PromptProgress;
use protocol::attachment::NewAttachment;
use protocol::capability::approvals::{ApprovalMode, Asks, Request};
use protocol::capability::output::TodoList;
use protocol::event::{About, AgentRunState, EventBody, TurnOutcome};
use protocol::model::limits::Limit;
use protocol::model::{CacheRequest, MessageId, SubagentId, ToolUseId};
use protocol::tail::{DeltaChange, Retrying, StreamDelta};
use said::FailedRequests;
use serde_json::Value;
use subagents::Subagents;
use surrogates::repair_lone_surrogates;
use tasks::Tasks;
use todos::Todos;
use turn_end::{TurnModels, turn_ended};

use super::super::tool_servers::Servers;
use super::super::typed;
use super::{
    blocks, calls, compaction, denied, limits, own_turns, pending, prompt, retrying, said, streaming, subagents,
    surrogates, tasks, todos, turn_end, user,
};
use crate::ToolServers;

#[derive(Debug, PartialEq)]
pub struct Normalized {
    /// Calls the agent went on without, which no line says itself. Each goes in the log before `parsed`, with no raw
    /// line.
    pub dropped: Vec<ToolUseId>,
    pub parsed: Parsed,
    /// Goes in the log after `parsed`, with no raw line. It's the background tasks listed again once a subagent's
    /// start or end changes them, or why the agent starts a turn by itself.
    pub after: Option<EventBody>,
    pub todos: Option<TodoList>,
}

/// `Delta` and `Retrying` are live only, and `EventWithImages`'s `raw` is the line without the images.
/// `UnsupportedControl` and `RefusedForm` need an error reply, or the session hangs.
#[derive(Debug, PartialEq)]
pub enum Parsed {
    Event(EventBody),
    EventWithImages { body: EventBody, images: Vec<NewAttachment>, raw: String },
    Delta(StreamDelta),
    Retrying(Retrying),
    UnsupportedControl { request_id: String, subtype: String },
    RefusedForm { request_id: String, reason: &'static str },
    QuestionCheck { request_id: String, main_call: Option<protocol::model::ToolUseId> },
    Drop,
    ControlReply { request_id: String, answer: Result<Value, String> },
    Prompt { uuid: String, progress: PromptProgress },
    Request(CacheRequest),
    Limits(Vec<Limit>),
}

#[derive(Debug, Default)]
pub struct Normalizer {
    /// The index of each message's streaming block, and the subagent writing it, if one is.
    pub(super) streaming: HashMap<MessageId, (u32, Option<SubagentId>)>,
    pub(super) calls: OpenCalls,
    pub(super) tasks: Tasks,
    pub(super) todos: Todos,
    pub(super) servers: Servers,
    pub(super) pending_calls: PendingCalls,
    pub(super) models: TurnModels,
    pub(super) subagents: Subagents,
    pub(super) compactions: Compactions,
    pub(super) failed: FailedRequests,
    pub(super) own_turns: OwnTurns,
    pub(super) mode: Option<ApprovalMode>,
}

impl Normalizer {
    pub(crate) fn launched_with(servers: Option<&ToolServers>) -> Self {
        Self { servers: Servers::launched_with(servers), ..Self::default() }
    }

    pub fn line(&mut self, line: &str) -> Normalized {
        let Some(value) = value_of(line) else {
            return Normalized { dropped: Vec::new(), parsed: unparsed(), after: None, todos: None };
        };
        let from = self.subagents.of_line(&value);
        let answered = self.calls.note(&value, from.as_ref());
        let dropped = self.pending_calls.note(&value);
        let own_turn = self.own_turns.note(&value, &self.tasks);
        let noted = self.tasks.note(&value, &self.calls);
        let todos = self.todos.note(&value, from.as_ref());
        self.servers.note(&value);
        let in_foreground = self.tasks.in_foreground(&value);
        if let Some(body) = self.subagents.read(&value) {
            let relisted = noted.map(|mut list| {
                self.list(&mut list);
                list
            });
            // A list said again comes only after a subagent's line, and a turn's reason only after its `init`.
            return Normalized { dropped, parsed: Parsed::Event(body), after: relisted.or(own_turn), todos };
        }
        if let Some(parsed) = self.compactions.read(&value) {
            return Normalized { dropped, parsed, after: own_turn, todos };
        }
        let mut parsed = match noted {
            Some(list) => Parsed::Event(list),
            None => tasks::changed(&value, in_foreground)
                .unwrap_or_else(|| parse_value(&value, line.len(), &self.subagents, &self.servers)),
        };
        if let Parsed::Event(body) = &mut parsed {
            self.list(body);
        }
        if let Parsed::Event(body) | Parsed::EventWithImages { body, .. } = &mut parsed {
            denied::say(body, &value, &answered);
            typed::say(body, &answered, &value);
        }
        self.asking(&mut parsed, &value);
        if let Parsed::Delta(delta) = &parsed {
            self.streamed(delta);
        }
        if let Parsed::Event(EventBody::Assistant { message_id: Some(id), blocks, first_index, .. }) = &mut parsed {
            // The block that streamed is this one, so no later block can take its place. Claude sends one block
            // per event, and if several come at once, which of them streamed can't be told.
            let streamed = self.streaming.remove(id).map(|(index, _)| index);
            *first_index = streamed.filter(|_| blocks.len() == 1);
        }
        if let Parsed::Event(body) = &parsed {
            self.models.note(body);
            self.failed.note(body);
        }
        // Whatever a turn left streaming, such as when it was cancelled, is over, but for what a subagent in the
        // background is writing, since it carries on.
        if let Parsed::Event(EventBody::TurnEnded { models, outcome, request_failed, .. }) = &mut parsed {
            *models = self.models.take();
            *request_failed = self.failed.ended_on_one() && *outcome == TurnOutcome::Error;
            let subagents = &self.subagents;
            self.streaming
                .retain(|_, (_, writer)| writer.as_ref().is_some_and(|writer| subagents.in_background(writer)));
            self.pending_calls.turn_ended();
            self.calls.turn_ended();
            self.todos.turn_ended();
        }
        Normalized { dropped, parsed, after: own_turn, todos }
    }

    fn streamed(&mut self, delta: &StreamDelta) {
        match delta.change {
            DeltaChange::BlockStart { index, .. }
            | DeltaChange::Text { index, .. }
            | DeltaChange::Thinking { index, .. }
            | DeltaChange::ToolInput { index, .. } => {
                self.streaming.insert(delta.message_id.clone(), (index, delta.subagent.clone()));
            }
            DeltaChange::MessageStop => {
                self.streaming.remove(&delta.message_id);
            }
            DeltaChange::Unknown => {}
        }
    }

    fn asking(&mut self, parsed: &mut Parsed, value: &Value) {
        if let Parsed::Event(EventBody::AgentInit { mode: Some(mode), .. } | EventBody::AgentMode { mode, .. }) = parsed
        {
            self.mode = Some(*mode);
        }
        if let Parsed::Event(EventBody::ApprovalRequested { asked_by, request, .. }) = parsed {
            *asked_by = Subagents::asked_by(value);
            // With full access, the CLI asks only where it asks whatever the mode, such as for a removal, and an older
            // CLI doesn't mark those.
            if self.mode == Some(super::super::claims::full_access()) && matches!(request.asks, Asks::Call { .. }) {
                request.always = true;
                request.suggested.clear();
            }
        }
    }

    pub(super) fn list(&mut self, body: &mut EventBody) {
        if let EventBody::AgentTasks { tasks, stopped } = body {
            *stopped = self.tasks.listed(tasks, &self.subagents);
        }
    }
}

#[cfg(test)]
pub(super) fn parse_line(line: &str) -> Parsed {
    value_of(line)
        .map_or_else(unparsed, |value| parse_value(&value, line.len(), &Subagents::default(), &Servers::default()))
}

pub(crate) fn value_of(line: &str) -> Option<Value> {
    serde_json::from_str::<Value>(line)
        // A JavaScript string can hold half of a surrogate pair, which JSON.stringify writes as an escape.
        .or_else(|_| serde_json::from_str::<Value>(&repair_lone_surrogates(line)))
        .ok()
}

fn unparsed() -> Parsed {
    Parsed::Event(EventBody::AgentOther { kind: "unparsed".into(), subagent: None })
}

fn parse_value(value: &Value, raw_bytes: usize, subagents: &Subagents, servers: &Servers) -> Parsed {
    let kind = str_of(value, "type").unwrap_or("unknown");
    let from = subagents.of_line(value);
    match kind {
        "assistant" => Parsed::Event(said::message(value, from.clone()).unwrap_or_else(|| assistant(value, from))),
        "user" => user::line(value, from),
        "result" => Parsed::Event(turn_ended(value)),
        "system" => system(value, servers),
        "stream_event" => streaming::event(value, from),
        "control_request" => control_request(value, raw_bytes),
        "control_cancel_request" => match str_of(value, "request_id") {
            // Nobody decided it.
            Some(id) => {
                Parsed::Event(EventBody::ApprovalResolved { approval_id: id.into(), decision: None, by_setting: false })
            }
            None => other(kind),
        },
        "control_response" => control_reply(value),
        "command_lifecycle" => prompt::command_lifecycle(value),
        "rate_limit_event" => limits::rate_limit_event(value),
        // How long a call has been running, every few seconds. A client times a running call itself.
        "tool_progress" => Parsed::Drop,
        _ => other(kind),
    }
}

/// An `AgentOther` event of `kind`, with no subagent, since not every line's `parent_tool_use_id` names one.
pub(super) fn other(kind: &str) -> Parsed {
    Parsed::Event(EventBody::AgentOther { kind: kind.to_string(), subagent: None })
}

pub(super) fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(super) fn id_of<T: From<String>>(value: &Value, key: &str) -> Option<T> {
    string_of(value, key).map(T::from)
}

pub(super) fn string_of(value: &Value, key: &str) -> Option<String> {
    str_of(value, key).map(str::to_string)
}

fn control_reply(value: &Value) -> Parsed {
    let response = value.get("response").unwrap_or(&Value::Null);
    match str_of(response, "request_id") {
        Some(request_id) => Parsed::ControlReply {
            request_id: request_id.to_string(),
            answer: if str_of(response, "subtype") == Some("error") {
                Err(str_of(response, "error").unwrap_or("the agent refused").to_string())
            } else {
                Ok(response.get("response").cloned().unwrap_or(Value::Null))
            },
        },
        None => Parsed::Drop,
    }
}

fn system(value: &Value, servers: &Servers) -> Parsed {
    let subtype = str_of(value, "subtype").unwrap_or("unknown");
    match subtype {
        "init" => Parsed::Event(EventBody::AgentInit {
            launch_only: false,
            recovered: false,
            agent_conversation_id: id_of(value, "session_id"),
            model: string_of(value, "model"),
            cwd: string_of(value, "cwd"),
            mode: str_of(value, "permissionMode").map(super::super::mode::mode),
            agent_version: string_of(value, "claude_code_version"),
        }),
        "session_state_changed" => Parsed::Event(EventBody::AgentState {
            state: match str_of(value, "state") {
                Some("idle") => AgentRunState::Idle,
                Some("running") => AgentRunState::Running,
                Some("requires_action") => AgentRunState::RequiresAction,
                _ => AgentRunState::Unknown,
            },
        }),
        "background_tasks_changed" => tasks::listed(value, servers),
        "status" => match (str_of(value, "permissionMode"), str_of(value, "status")) {
            (Some(mode), _) => Parsed::Event(EventBody::AgentMode { mode: super::super::mode::mode(mode), from: None }),
            // Sent as each request to the model starts, which the run's state already says.
            (None, Some("requesting")) => Parsed::Drop,
            (None, _) => other("system/status"),
        },
        "api_retry" => retrying::read(value),
        // A running token count for a spinner, several a second.
        "thinking_tokens"
        // What the CLI's own interface shows of git and GitHub, which the worker reads itself.
        | "vcs_state_changed"
        | "code_change_published"
        // `Todos::note` reads these.
        | "task_list_statuses" => Parsed::Drop,
        other_subtype => other(&format!("system/{other_subtype}")),
    }
}

fn assistant(value: &Value, subagent: Option<SubagentId>) -> EventBody {
    let message = value.get("message").unwrap_or(&Value::Null);
    EventBody::Assistant {
        message_id: id_of(message, "id"),
        subagent,
        model: string_of(message, "model"),
        blocks: blocks::read(message.get("content")),
        // A Normalizer knows it from the deltas before.
        first_index: None,
    }
}

fn control_request(value: &Value, raw_bytes: usize) -> Parsed {
    let request = value.get("request").unwrap_or(&Value::Null);
    let request_id = string_of(value, "request_id").unwrap_or_default();
    let subtype = str_of(request, "subtype").unwrap_or("unknown");
    if subtype == "hook_callback" && request["callback_id"] == crate::claude::login_check::QUESTION_HOOK {
        let input = &request["input"];
        let main_call = str_of(input, "tool_use_id")
            .filter(|id| {
                !id.is_empty()
                    && request["tool_use_id"].as_str() == Some(*id)
                    && input["hook_event_name"] == "PreToolUse"
                    && input["tool_name"]
                        .as_str()
                        .and_then(|name| name.strip_prefix(crate::claude::login_check::QUESTION_PREFIX))
                        .is_some_and(protocol::worker::is_question_tool)
                    && input.get("agent_id").is_none()
            })
            .map(Into::into);
        return Parsed::QuestionCheck { request_id, main_call };
    }
    let (approval, about) = match subtype {
        "elicitation" => {
            if request_id.trim().is_empty() {
                return Parsed::RefusedForm { request_id, reason: "Claude Code sent a form without a request ID." };
            }
            let parsed = crate::mcp_forms::Elicitation {
                mode: request.get("mode"),
                server: request["mcp_server_name"].as_str(),
                message: request["message"].as_str(),
                schema: &request["requested_schema"],
                raw_bytes,
            }
            .parse();
            let form = match parsed {
                Ok(form) => form,
                Err(reason) => return Parsed::RefusedForm { request_id, reason },
            };
            (Request { asks: Asks::Server(form), suggested: Vec::new(), always: false, why: None }, About::Itself)
        }
        "can_use_tool" => {
            let tool = str_of(request, "tool_name").unwrap_or_default();
            (
                super::super::approvals::request(tool, &request["input"], request),
                About::call(id_of(request, "tool_use_id")),
            )
        }
        _ => return Parsed::UnsupportedControl { request_id, subtype: subtype.to_string() },
    };
    Parsed::Event(EventBody::ApprovalRequested {
        approval_id: request_id.into(),
        request: Box::new(approval),
        about,
        // A Normalizer knows it from the subagents it's heard start.
        asked_by: None,
    })
}

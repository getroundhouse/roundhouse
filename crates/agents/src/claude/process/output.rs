use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::capability::Report;
use protocol::capability::output::TodoList;
use protocol::event::{ApprovalChange, EventBody};
use protocol::model::CacheRequest;
use serde_json::json;
use tokio::sync::mpsc;
use tracing::warn;

use super::{Shared, context, plan, usage, write_line};
use crate::AgentOutput;
use crate::claude::approvals::Waiting;
use crate::claude::login_check::Output;
use crate::claude::normalize::{Normalized, Normalizer, Parsed, PromptProgress};
use crate::claude::tool_servers;

pub(super) async fn read_stdout(
    mut stdout: Output,
    mut normalizer: Normalizer,
    shared: Arc<Shared>,
    output: mpsc::Sender<AgentOutput>,
    recovered: bool,
) {
    let mut buffer = Vec::new();
    let mut answering = Answering::default();
    while let Some(line) = stdout.next(&mut buffer).await {
        if let Some(tap) = &shared.tap {
            tap.read(&super::capture::safe_line(&line));
        }
        if line.trim().is_empty() {
            continue;
        }
        let Normalized { dropped, parsed, after, todos } = normalizer.line(&line);
        let dropped = dropped.into_iter().map(|tool_use_id| EventBody::ToolCallDropped { tool_use_id });
        if !deliver_shown(&shared, &output, dropped).await {
            return;
        }
        let item = match parsed {
            Parsed::Drop => {
                if !deliver_todos(&shared, &output, todos).await {
                    return;
                }
                continue;
            }
            Parsed::ControlReply { request_id, answer } => {
                if !deliver_servers(&shared, &output, &request_id, &answer).await {
                    return;
                }
                if let Some(waiting) = shared.pending_controls.lock().remove(&request_id) {
                    let _ = waiting.send(answer);
                }
                continue;
            }
            Parsed::Delta(delta) => AgentOutput::Delta(delta),
            Parsed::Retrying(retrying) => AgentOutput::Retrying(retrying),
            Parsed::EventWithImages { body, images, raw } => {
                AgentOutput::Event { body, raw: Some(raw), attachments: images }
            }
            Parsed::Prompt { uuid, progress } => answering.took(prompt_progress(&shared, &uuid, progress), line),
            Parsed::Request(request) => AgentOutput::Report(Report::Cache { request: answering.name(request) }),
            Parsed::Limits(limits) => usage::said(&shared, &limits),
            Parsed::QuestionCheck { request_id, main_call } => {
                let checked = main_call.is_some_and(|id| shared.questions.checked_call(id));
                answer_question_check(&shared, &request_id, checked).await;
                continue;
            }
            Parsed::UnsupportedControl { request_id, subtype } => {
                refuse_control(&shared, &request_id, &subtype).await;
                let kind = format!("control_request/{subtype}");
                AgentOutput::event(EventBody::AgentOther { kind, subagent: None }, Some(line))
            }
            Parsed::Event(body) => match event_item(&shared, &output, &mut answering, body, line, recovered).await {
                Some(item) => item,
                None => continue,
            },
        };
        if !deliver_said(&shared, &output, item, after, todos).await {
            return;
        }
    }
}

async fn event_item(
    shared: &Arc<Shared>,
    output: &mpsc::Sender<AgentOutput>,
    answering: &mut Answering,
    mut body: EventBody,
    line: String,
    recovering: bool,
) -> Option<AgentOutput> {
    if !plan::passed_on(shared, output, &body).await {
        return None;
    }
    // Claude can acknowledge the first prompt before its init. Only an earlier opening
    // still needs the history if the process stops.
    if let EventBody::AgentInit { recovered, .. } = &mut body {
        *recovered = recovering && !shared.confirmed.load(Ordering::SeqCst);
    }
    note(shared, &mut body, &line);
    answering.note(&body);
    // Not of a launch that hasn't opened, which may be about to be replaced by another.
    if opens(&body) || shared.confirmed.load(Ordering::SeqCst) {
        context::heard(shared, &body, &line);
        context::after(shared, &body, output);
        usage::after(shared, &body, output);
    }
    Some(AgentOutput::event(body, Some(line)))
}

async fn deliver_servers(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    request_id: &str,
    answer: &Result<serde_json::Value, String>,
) -> bool {
    let servers = shared.tool_servers.lock().answered(request_id, answer);
    match servers {
        Some(servers) => deliver(shared, output, AgentOutput::Report(servers)).await,
        None => true,
    }
}

async fn deliver_said(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    item: AgentOutput,
    after: Option<EventBody>,
    todos: Option<TodoList>,
) -> bool {
    let opened = matches!(&item, AgentOutput::Event { body, .. } if opens(body));
    if opened && !confirm(shared, output).await {
        return false;
    }
    let servers = match &item {
        AgentOutput::Event { body, raw: Some(line), .. } => {
            tool_servers::said(body, line).map(|servers| shared.tool_servers.lock().listed(servers))
        }
        AgentOutput::Event { raw: None, .. }
        | AgentOutput::Delta(_)
        | AgentOutput::Retrying(_)
        | AgentOutput::Report(_)
        | AgentOutput::Exited { .. } => None,
    };
    if !deliver(shared, output, item).await || !deliver_shown(shared, output, after).await {
        return false;
    }
    if let Some(servers) = servers
        && !deliver(shared, output, AgentOutput::Report(servers)).await
    {
        return false;
    }
    deliver_todos(shared, output, todos).await
}

async fn deliver_todos(shared: &Shared, output: &mpsc::Sender<AgentOutput>, todos: Option<TodoList>) -> bool {
    match todos {
        Some(list) => deliver(shared, output, AgentOutput::Report(Report::Todos(list))).await,
        None => true,
    }
}

/// Whether the CLI has taken a prompt that no request has answered yet.
#[derive(Default)]
struct Answering(bool);

impl Answering {
    /// A turn's end forgets the prompt, since a turn the agent starts by itself answers none.
    fn note(&mut self, body: &EventBody) {
        if let EventBody::PromptTaken { .. } = body {
            self.0 = true;
        } else if let EventBody::TurnEnded { .. } = body {
            self.0 = false;
        }
    }

    fn took(&mut self, body: EventBody, line: String) -> AgentOutput {
        self.note(&body);
        AgentOutput::event(body, Some(line))
    }

    fn name(&mut self, mut request: CacheRequest) -> CacheRequest {
        request.first_for_prompt = std::mem::take(&mut self.0);
        request
    }
}

async fn deliver_shown(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    bodies: impl IntoIterator<Item = EventBody>,
) -> bool {
    for body in bodies {
        if !deliver(shared, output, AgentOutput::event(body, None)).await {
            return false;
        }
    }
    true
}

/// The CLI reads a prompt only once it has opened the conversation. A prompt cancelled before the first turn gets no
/// `init`, so by `init` alone a chat stopped as it started would stay at work on a prompt the CLI dropped.
fn opens(body: &EventBody) -> bool {
    matches!(body, EventBody::AgentInit { .. } | EventBody::PromptTaken { .. } | EventBody::PromptDropped { .. })
}

async fn confirm(shared: &Shared, output: &mpsc::Sender<AgentOutput>) -> bool {
    if shared.confirmed.swap(true, Ordering::SeqCst) {
        return true;
    }
    shared.unconfirmed_prompts.lock().clear();
    let held: Vec<_> = shared.held_output.lock().drain(..).collect();
    for item in held {
        if output.send(item).await.is_err() {
            return false;
        }
    }
    true
}

/// False once nobody is reading.
pub(super) async fn deliver(shared: &Shared, output: &mpsc::Sender<AgentOutput>, item: AgentOutput) -> bool {
    let _saying = shared.covering.saying.lock().await;
    let closed = shared.covering.took_in(&item);
    if !send_on(shared, output, item).await {
        return false;
    }
    match closed {
        Some(closed) => send_on(shared, output, AgentOutput::Report(closed)).await,
        None => true,
    }
}

/// False once nobody is reading.
pub(super) async fn send_on(shared: &Shared, output: &mpsc::Sender<AgentOutput>, item: AgentOutput) -> bool {
    if !shared.confirmed.load(Ordering::SeqCst) {
        shared.held_output.lock().push(item);
        return true;
    }
    output.send(item).await.is_ok()
}

/// Only a prompt the CLI hasn't taken can be taken or dropped, so the cancel that ends a turn says nothing of the
/// prompts it took.
fn prompt_progress(shared: &Shared, uuid: &str, progress: PromptProgress) -> EventBody {
    let unchanged = || EventBody::AgentOther { kind: "command_lifecycle".to_string(), subagent: None };
    let moved = match progress {
        PromptProgress::Started | PromptProgress::Cancelled => shared.untaken.lock().remove(uuid),
        PromptProgress::Other => None,
    };
    match progress {
        PromptProgress::Started => moved.iter().for_each(|prompt| shared.compacts.lock().taken(uuid, *prompt)),
        PromptProgress::Cancelled => shared.compacts.lock().dropped(uuid),
        PromptProgress::Other => {}
    }
    match (progress, moved) {
        (PromptProgress::Started, Some(prompt)) => EventBody::PromptTaken { prompt },
        (PromptProgress::Cancelled, Some(prompt)) => EventBody::PromptDropped { prompt },
        (PromptProgress::Started | PromptProgress::Cancelled | PromptProgress::Other, _) => unchanged(),
    }
}

async fn answer_question_check(shared: &Shared, request_id: &str, checked: bool) {
    let response = if checked {
        // Leave the CLI's permission checks in place.
        json!({})
    } else {
        json!({"hookSpecificOutput":{
            "hookEventName":"PreToolUse", "permissionDecision":"deny",
            "permissionDecisionReason":protocol::worker::ASK_PARENT
        }})
    };
    let reply = json!({"type":"control_response","response":{
        "subtype":"success","request_id":request_id,"response":response,
    }});
    send_control_reply(shared, &reply).await;
}

async fn refuse_control(shared: &Shared, request_id: &str, subtype: &str) {
    warn!(
        name: "claude.control_request_unsupported",
        subtype,
        "Answering an unsupported control request with an error"
    );
    let reply = json!({"type":"control_response","response":{
        "subtype":"error","request_id":request_id,"error":format!("{subtype} is not supported by this host"),
    }});
    send_control_reply(shared, &reply).await;
}

async fn send_control_reply(shared: &Shared, reply: &serde_json::Value) {
    if let Err(e) = write_line(shared, reply).await {
        warn!(name: "claude.control_request_unanswered", error = format!("{e:#}"), "Couldn't answer a control request");
    }
}

fn note(shared: &Shared, body: &mut EventBody, line: &str) {
    if matches!(body, EventBody::TurnEnded { .. }) {
        shared.questions.turn_ended();
    }
    shared.compacts.lock().answer(body);
    track_approval(shared, body, line);
}

fn track_approval(shared: &Shared, body: &EventBody, line: &str) {
    match body.approval_change() {
        Some(ApprovalChange::Opens { approval_id, request }) => {
            let asked = serde_json::from_str::<serde_json::Value>(line).unwrap_or_default();
            let asked = &asked["request"];
            let waiting = Waiting { input: asked["input"].clone(), asks: request.asks.clone() };
            shared.waiting.lock().insert(approval_id.clone(), waiting);
        }
        Some(ApprovalChange::Closes(approval_id)) => {
            shared.waiting.lock().remove(approval_id);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(body: serde_json::Value) -> EventBody {
        serde_json::from_value(body).unwrap()
    }

    fn named(answering: &mut Answering) -> bool {
        answering.name(serde_json::from_str("{}").unwrap()).first_for_prompt
    }

    #[test]
    fn only_the_first_request_after_a_prompt_is_the_first_for_it() {
        let mut answering = Answering::default();
        assert!(!named(&mut answering), "a turn the agent started by itself");

        answering.note(&event(json!({"type": "prompt_taken", "prompt": 7})));

        assert!(named(&mut answering));
        assert!(!named(&mut answering), "the next request of the same turn");
    }

    #[test]
    fn a_turn_that_ends_before_any_request_forgets_its_prompt() {
        let mut answering = Answering::default();
        answering.note(&event(json!({"type": "prompt_taken", "prompt": 7})));

        answering.note(&event(json!({"type": "turn_ended", "outcome": "cancelled", "result": null,
            "duration_ms": null, "cost_usd": null, "num_turns": null})));

        assert!(!named(&mut answering), "the next turn's first request is one the agent starts by itself");
    }

    #[test]
    fn normalizer_emits_todos_for_task_tools_and_status_events_but_not_todo_write() {
        use protocol::capability::output::{Todo, TodoStatus};

        let mut normalizer = Normalizer::default();
        let create_call = json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "c1", "name": "TaskCreate", "input": {"subject": "Ship steps tray", "activeForm": "Shipping steps tray"}}
        ]}});
        assert_eq!(normalizer.line(&create_call.to_string()).todos, None);

        let create_result = json!({
            "type": "user",
            "message": {"content": [{"type": "tool_result", "tool_use_id": "c1", "content": "Task #1 created"}]},
            "tool_use_result": {"task": {"id": "1", "subject": "Ship steps tray"}}
        });
        let created = normalizer.line(&create_result.to_string()).todos.expect("TaskCreate result updates checklist");
        assert!(Report::Todos(created.clone()).allowed(&crate::claude::claims::claims()), "Claude claims output.todos");
        assert_eq!(
            created.items,
            vec![Todo {
                id: Some("1".into()),
                text: "Ship steps tray".into(),
                status: TodoStatus::Pending,
                doing: Some("Shipping steps tray".into()),
                priority: None,
                after: Vec::new(),
            }]
        );

        let status_update = json!({"type": "system", "subtype": "task_list_statuses", "statuses": [{"id": "1", "status": "in_progress"}]});
        let updated = normalizer.line(&status_update.to_string());
        assert_eq!(updated.parsed, Parsed::Drop);
        assert_eq!(updated.todos.expect("status event updates checklist").items[0].status, TodoStatus::InProgress);

        let legacy = json!({"type": "assistant", "message": {"id": "m2", "content": [
            {"type": "tool_use", "id": "c2", "name": "TodoWrite", "input": {"todos": [{"content": "Old", "status": "pending"}]}}
        ]}});
        assert_eq!(normalizer.line(&legacy.to_string()).todos, None);
    }
}

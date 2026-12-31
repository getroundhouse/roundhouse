use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::capability::Report;
use protocol::capability::approvals::Asks;
use protocol::capability::output::TodoList;
use protocol::event::{ApprovalChange, EventBody, NoticeLevel};
use protocol::model::ToolUseId;
use serde_json::json;
use tokio::sync::mpsc;
use tracing::warn;

use super::execution::Conversation;
use super::lifecycle::{self, Answering};
use super::{Shared, context, plan, usage, write_line};
use crate::AgentOutput;
use crate::claude::approvals::Waiting;
use crate::claude::login_check::Output;
use crate::claude::normalize::{Normalized, Normalizer, Parsed};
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
                if !control_answered(&shared, &output, &request_id, answer).await {
                    return;
                }
                continue;
            }
            Parsed::Delta(delta) => AgentOutput::Delta(delta),
            Parsed::Retrying(retrying) => AgentOutput::Retrying(retrying),
            Parsed::EventWithImages { body, images, raw } => {
                AgentOutput::event_with_attachments(body, Some(raw), images)
            }
            Parsed::Prompt { uuid, progress } => {
                if !lifecycle::said(&shared, &output, &mut answering, &uuid, progress, line).await {
                    return;
                }
                continue;
            }
            Parsed::Request(request) => AgentOutput::Report(Report::Cache { request: answering.name(request) }),
            Parsed::Limits(limits) => usage::said(&shared, limits),
            Parsed::QuestionCheck { request_id, main_call } => {
                answer_question_check(&shared, &request_id, main_call).await;
                continue;
            }
            Parsed::RefusedForm { request_id, reason } => refuse_form(&shared, &request_id, reason).await,
            Parsed::UnsupportedControl { request_id, subtype } => {
                refuse_control(&shared, &request_id, &subtype, line).await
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
    if !shared.server_forms
        && let EventBody::ApprovalRequested { approval_id, request, .. } = &body
        && matches!(request.asks, Asks::Server(_))
    {
        control_error(shared, approval_id.as_str(), "This hub cannot show server forms.").await;
        return None;
    }
    if !plan::passed_on(shared, output, &body).await {
        return None;
    }
    // Claude can acknowledge the first prompt before its init. Only an earlier opening
    // still needs the history if the process stops.
    if let EventBody::AgentInit { recovered, .. } = &mut body {
        *recovered = recovering && !shared.confirmed.load(Ordering::SeqCst);
    }
    if matches!(body, EventBody::TurnEnded { .. }) {
        shared.questions.turn_ended();
    }
    answering.note(&body);
    // Not of a launch that hasn't opened, which may be about to be replaced by another.
    if opens(&body) || shared.confirmed.load(Ordering::SeqCst) {
        context::heard(shared, &body, &line);
        context::after(shared, &body, output);
        usage::after(shared, &body, output);
    }
    Some(AgentOutput::event(body, Some(line)))
}

/// False once nobody is reading.
async fn control_answered(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    request_id: &str,
    answer: Result<serde_json::Value, String>,
) -> bool {
    let servers = shared.tool_servers.lock().answered(request_id, &answer);
    if let Some(servers) = servers
        && !deliver(shared, output, AgentOutput::Report(servers)).await
    {
        return false;
    }
    if let Some(waiting) = shared.pending_controls.lock().remove(request_id) {
        let _ = waiting.send(answer);
    }
    true
}

async fn deliver_said(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    item: AgentOutput,
    after: Option<EventBody>,
    todos: Option<TodoList>,
) -> bool {
    let servers = match &item {
        AgentOutput::Event { body, raw: Some(line), .. } => {
            tool_servers::said(body, line).map(|servers| shared.tool_servers.lock().listed(servers))
        }
        AgentOutput::Event { raw: None, .. }
        | AgentOutput::Delta(_)
        | AgentOutput::Retrying(_)
        | AgentOutput::Report(_)
        | AgentOutput::Execution(_)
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
    matches!(
        body,
        EventBody::AgentInit { .. }
            | EventBody::TurnEnded { .. }
            | EventBody::PromptTaken { .. }
            | EventBody::PromptDropped { .. }
    )
}

pub(super) async fn confirm(shared: &Shared, output: &mpsc::Sender<AgentOutput>) -> bool {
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
    let mut state = shared.state.lock().await;
    deliver_locked(shared, &mut state, output, item).await
}

pub(super) async fn deliver_locked(
    shared: &Shared,
    state: &mut Conversation,
    output: &mpsc::Sender<AgentOutput>,
    mut item: AgentOutput,
) -> bool {
    let mut approval_changed = false;
    if let AgentOutput::Event { body, raw, .. } = &mut item {
        if opens(body) && !confirm(shared, output).await {
            return false;
        }
        if matches!(body, EventBody::AgentInit { .. } | EventBody::PromptTaken { .. }) {
            state.begin(shared).await;
        }
        state.compacts.answer(body);
        if let Some(line) = raw {
            approval_changed = track_approval(state, body, line) && shared.confirmed.load(Ordering::SeqCst);
        }
    }
    let ended = matches!(item, AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. });
    let dropped = matches!(item, AgentOutput::Event { body: EventBody::PromptDropped { .. }, .. });
    let closed = shared.covering.took_in(&item);
    if !send_on(shared, output, item).await {
        return false;
    }
    if let Some(closed) = closed
        && !send_on(shared, output, AgentOutput::Report(closed)).await
    {
        return false;
    }
    if ended {
        state.ended(shared).await;
    } else if dropped {
        state.compact_dropped(shared).await;
    } else if approval_changed {
        state.report(shared).await;
    }
    true
}

/// False once nobody is reading.
pub(super) async fn send_on(shared: &Shared, output: &mpsc::Sender<AgentOutput>, item: AgentOutput) -> bool {
    if !shared.confirmed.load(Ordering::SeqCst) {
        shared.held_output.lock().push(item);
        return true;
    }
    output.send(item).await.is_ok()
}

async fn answer_question_check(shared: &Arc<Shared>, request_id: &str, main_call: Option<ToolUseId>) {
    let response = if main_call.is_some_and(|id| shared.questions.checked_call(id)) {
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
    send_control_reply(shared, reply).await;
}

async fn refuse_control(shared: &Arc<Shared>, request_id: &str, subtype: &str, line: String) -> AgentOutput {
    warn!(
        name: "claude.control_request_unsupported",
        subtype,
        "Answering an unsupported control request with an error"
    );
    control_error(shared, request_id, &format!("{subtype} is not supported by this host")).await;
    let kind = format!("control_request/{subtype}");
    AgentOutput::event(EventBody::AgentOther { kind, subagent: None }, Some(line))
}

async fn refuse_form(shared: &Arc<Shared>, request_id: &str, reason: &str) -> AgentOutput {
    control_error(shared, request_id, reason).await;
    AgentOutput::event(EventBody::Notice { level: NoticeLevel::Warning, message: reason.into(), subagent: None }, None)
}

async fn control_error(shared: &Arc<Shared>, request_id: &str, reason: &str) {
    let reply = json!({"type":"control_response","response":{
        "subtype":"error","request_id":request_id,"error":reason,
    }});
    send_control_reply(shared, reply).await;
}

async fn send_control_reply(shared: &Arc<Shared>, reply: serde_json::Value) {
    if let Err(e) = write_line(shared, reply).await {
        warn!(name: "claude.control_request_unanswered", error = format!("{e:#}"), "Couldn't answer a control request");
    }
}

fn track_approval(state: &mut Conversation, body: &EventBody, line: &str) -> bool {
    match body.approval_change() {
        Some(ApprovalChange::Opens { approval_id, request }) => {
            let asked = serde_json::from_str::<serde_json::Value>(line).unwrap_or_default();
            let asked = &asked["request"];
            let waiting = Waiting { input: asked["input"].clone(), asks: request.asks.clone() };
            state.waiting.insert(approval_id.clone(), waiting);
            matches!(body, EventBody::ApprovalRequested { asked_by: None, .. }) && state.asked(approval_id)
        }
        Some(ApprovalChange::Closes(approval_id)) => {
            state.waiting.remove(approval_id);
            state.answered(approval_id)
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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

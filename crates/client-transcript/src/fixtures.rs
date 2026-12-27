use client_core::session_log::SessionLog;
use protocol::capability::approvals::Asks;
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{EventBody, SessionEvent, TurnOutcome};
use protocol::fixtures;
pub(crate) use protocol::fixtures::event;
use protocol::model::{Place, Rev, Subagent, SubagentStatus};
use protocol::prompt::{Prompt, PromptFrom};

pub(crate) fn record(call: &str, status: SubagentStatus) -> Subagent {
    Subagent { in_background: true, status, rev: Rev::new(1), ..protocol::fixtures::subagent(call) }
}

pub(crate) fn log(events: impl IntoIterator<Item = SessionEvent>) -> SessionLog {
    let mut log = SessionLog::new(Place::default());
    for event in events {
        log.apply_event(event);
    }
    log
}

pub(crate) fn approval(request: fixtures::ApprovalRequest) -> protocol::client::reader::Body {
    let fixtures::ApprovalRequest { approval_id, request, about, asked_by } = request;
    let tool_use_id = about.tool_use_id().cloned();
    protocol::client::reader::Body::ApprovalRequested { approval_id, request: Box::new(request), tool_use_id, asked_by }
}

pub(crate) fn calls(ids: &[&str]) -> EventBody {
    calls_of(&Call::Command(fixtures::typed_command("make")), ids)
}

pub(crate) fn subagents(ids: &[&str]) -> EventBody {
    calls_of(&Call::Subagent(fixtures::typed_subagent("Find where the tests live.")), ids)
}

pub(crate) fn advised(ids: &[&str]) -> EventBody {
    calls_of(&Call::Advisor, ids)
}

fn calls_of(call: &Call, ids: &[&str]) -> EventBody {
    let blocks = ids.iter().map(|id| fixtures::typed_call(id, call.clone())).collect();
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

pub(crate) fn within(parent: &str, mut body: EventBody) -> EventBody {
    if let EventBody::Assistant { subagent, .. } | EventBody::AgentUser { subagent, .. } = &mut body {
        *subagent = Some(parent.into());
    }
    body
}

/// Makes `body` a message from the agent, as the agent sends the result of a tool the API runs, such as the advisor.
pub(crate) fn from_the_agent(body: EventBody) -> EventBody {
    let EventBody::AgentUser { subagent, blocks } = body else { return body };
    EventBody::Assistant { message_id: None, subagent, model: None, blocks, first_index: None }
}

pub(crate) fn result(id: &str) -> EventBody {
    let block = fixtures::typed_result(id, CallOutput::Words { text: format!("from {id}") }, false);
    EventBody::AgentUser { subagent: None, blocks: vec![block] }
}

pub(crate) fn asked_a_question(id: &str) -> EventBody {
    asking(id, fixtures::asking(vec![fixtures::question("Go on?", &[], false)]))
}

pub(crate) fn asked_to_use(id: &str) -> EventBody {
    asking(id, fixtures::to_run("ls"))
}

pub(crate) fn asking(id: &str, asks: Asks) -> EventBody {
    fixtures::approval_request(id, asks).into()
}

pub(crate) fn prompt(text: &str) -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text), from: PromptFrom::Person }
}

pub(crate) fn failed_request(parent: Option<&str>) -> EventBody {
    protocol::fixtures::request_failed("You've reached your limit.", parent)
}

pub(crate) fn turn_ended() -> EventBody {
    let mut ended = protocol::fixtures::turn_ended(TurnOutcome::Error);
    let EventBody::TurnEnded { request_failed, .. } = &mut ended else { unreachable!() };
    *request_failed = true;
    ended
}

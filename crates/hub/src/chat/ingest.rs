use protocol::capability::approvals::{ApprovalMode, Asks, Request};
use protocol::event::{About, EventBody};

/// What the hub logs for what a worker sent. Only the hub can change agents, settle a prompt, or record a chat
/// question, answer or withdrawal. `None` for what it says itself, or hears of another way.
pub(crate) fn from_worker(body: EventBody) -> Option<EventBody> {
    if matches!(body, EventBody::AgentLimits { .. } | EventBody::PromptTaken { .. } | EventBody::PromptDropped { .. }) {
        return None;
    }
    Some(allowed_from_worker(body))
}

fn allowed_from_worker(body: EventBody) -> EventBody {
    if let EventBody::Diagnostic { fact, .. } = &body
        && fact.adapter_claim().is_none()
    {
        return EventBody::Unknown;
    }
    let Some(ignored) = only_the_hubs(&body) else { return body };
    EventBody::Notice {
        level: protocol::event::NoticeLevel::Warning,
        message: format!("Roundhouse ignored a worker {ignored}."),
        subagent: None,
    }
}

fn only_the_hubs(body: &EventBody) -> Option<&'static str> {
    use protocol::prompt::PromptFrom;
    if matches!(body, EventBody::UserPrompt { from: PromptFrom::FreshContext, .. }) {
        return Some("request to restart the conversation");
    }
    if matches!(body, EventBody::ChatTitleChecked(_) | EventBody::WorkspaceTitleChecked(_)) {
        return Some("title check");
    }
    if matches!(body, EventBody::AgentChanged { .. }) {
        return Some("request to change agents");
    }
    if matches!(
        body,
        EventBody::QuestionAsked { .. }
            | EventBody::QuestionWithdrawn { .. }
            | EventBody::UserPrompt { from: PromptFrom::QuestionReply { .. }, .. }
    ) {
        return Some("event for a chat question");
    }
    if matches!(
        body,
        EventBody::CommandAsked { .. }
            | EventBody::CommandStarted { .. }
            | EventBody::CommandEnded { .. }
            | EventBody::ApprovalRequested { about: About::Command(_), .. }
    ) {
        return Some("event for a command on a connected computer");
    }
    if let EventBody::ApprovalRequested { approval_id, .. } | EventBody::ApprovalResolved { approval_id, .. } = body
        && approval_id.is_the_hubs()
    {
        return Some("event that used a reserved approval ID");
    }
    None
}

/// A call asked about with full access, which comes whatever the mode, as Claude's CLI asks before a command it can't
/// check. The person decides anything else, and anything in plan mode. The hub decides this, not an adapter, since
/// the setting is the hub's.
pub(crate) fn the_hub_allows(
    agent: protocol::model::AgentKind,
    mode: ApprovalMode,
    request: &Request,
    set_to: bool,
) -> bool {
    agent == protocol::model::AgentKind::Claude
        && set_to
        && mode.is_full_access()
        && matches!(request.asks, Asks::Call { .. })
}

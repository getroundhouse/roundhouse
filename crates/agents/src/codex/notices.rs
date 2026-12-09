use protocol::event::{EventBody, NoticeLevel};
use serde_json::Value;

use super::running::Shared;
use super::subagents::Scope;

pub(super) async fn warning(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let body = match params["message"].as_str() {
        Some(message) => notice(NoticeLevel::Warning, message.into(), scope),
        None => EventBody::AgentOther { kind: "warning".into(), subagent: scope.parent.clone() },
    };
    shared.run.event(body, Some(raw)).await;
}

pub(super) async fn error(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let message = params["error"]["message"].as_str().unwrap_or("Codex's request failed");
    shared.run.event(notice(NoticeLevel::Error, message.into(), scope), Some(raw)).await;
}

fn notice(level: NoticeLevel, message: String, scope: &Scope) -> EventBody {
    EventBody::Notice { level, message, subagent: scope.parent.clone() }
}

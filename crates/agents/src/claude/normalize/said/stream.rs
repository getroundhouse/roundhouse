use protocol::event::{EventBody, FailureKind, NoticeLevel, RequestFailure};
use protocol::model::SubagentId;
use serde_json::Value;

use super::super::str_of;

/// The CLI's name for the model of a message it wrote itself, such as one saying the API failed.
const NO_MODEL: &str = "<synthetic>";

pub(in super::super) fn message(value: &Value, subagent: Option<SubagentId>) -> Option<EventBody> {
    let message = value.get("message")?;
    if str_of(message, "model") != Some(NO_MODEL) {
        return None;
    }
    let text = text_of(message.get("content"));
    if value.get("is_api_error_message").and_then(Value::as_bool) != Some(true) {
        return Some(EventBody::Notice { level: NoticeLevel::Info, message: text, subagent });
    }
    let limit = value.get("api_error_params").and_then(|params| params.get("rate_limit_info"));
    let resets_at_ms =
        limit.and_then(|limit| limit.get("resetsAt")).and_then(Value::as_i64).map(|s| s.saturating_mul(1000));
    let kind = str_of(value, "error").map_or(FailureKind::Unknown, kind_of);
    let failure = RequestFailure { http_status: None, message: text, kind, resets_at_ms };
    Some(EventBody::RequestFailed { subagent, failure, again: None, tries: Vec::new() })
}

/// Sorts a failure by the categories the CLI's schema lists, rather than its words, which can change.
fn kind_of(error: &str) -> FailureKind {
    match error {
        "rate_limit" => FailureKind::Limit,
        "authentication_failed" | "oauth_org_not_allowed" | "verification_required" | "cloud_credential_error" => {
            FailureKind::SignIn
        }
        "account_on_hold" | "billing_error" => FailureKind::Account,
        "overloaded" => FailureKind::Overloaded,
        "server_error" => FailureKind::ServerError,
        "invalid_request" | "model_not_found" => FailureKind::Refused,
        _ => FailureKind::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Stream {
    Out,
    Err,
}

pub(in super::super) fn printed(value: &Value) -> Option<(Stream, String)> {
    if value.get("isReplay").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let text = text_of(value.get("message").and_then(|message| message.get("content")));
    let text = text.trim();
    let within = |tag: &str| text.strip_prefix(&format!("<{tag}>"))?.strip_suffix(&format!("</{tag}>")).map(str::trim);
    let (stream, said) = match within("local-command-stdout") {
        Some(said) => (Stream::Out, said),
        None => (Stream::Err, within("local-command-stderr")?),
    };
    Some((stream, said.to_string()))
}

pub(in super::super) fn printed_notice(stream: Stream, text: String) -> EventBody {
    let level = match stream {
        Stream::Out => NoticeLevel::Info,
        Stream::Err => NoticeLevel::Warning,
    };
    EventBody::Notice { level, message: text, subagent: None }
}

pub(in super::super) fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks.iter().filter_map(|block| str_of(block, "text")).collect(),
        _ => String::new(),
    }
}

#[derive(Debug, Default)]
pub(in super::super) struct FailedRequests {
    pub(super) last: bool,
}

impl FailedRequests {
    pub(in super::super) fn note(&mut self, body: &EventBody) {
        if matches!(body, EventBody::RequestFailed { subagent: None, .. }) {
            self.last = true;
        } else if matches!(
            body,
            EventBody::Assistant { subagent: None, .. } | EventBody::AgentUser { subagent: None, .. }
        ) {
            self.last = false;
        }
    }

    /// The CLI ends a turn on a failed request for several reasons, such as an error from the API or an image it can't
    /// send, so the reason it gives for the turn's end doesn't say.
    pub(in super::super) fn ended_on_one(&mut self) -> bool {
        std::mem::take(&mut self.last)
    }
}

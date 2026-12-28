use protocol::event::{EventBody, FailureKind, NoticeLevel, RequestFailure};
use protocol::model::SubagentId;
use protocol::tail::Retrying;
use serde_json::Value;

use super::running::Shared;
use super::state::Work;
use super::streaming;
use super::subagents::Scope;
use crate::AgentOutput;

/// Codex 0.177.1 sends this fixed pair of names even when `model/rerouted` names two different models.
/// Keep the original line in the log. Only the structured report can say which models were involved.
const REROUTE_WARNING: &str = "Your account was flagged for potentially high-risk cyber activity and this request was routed to \
     gpt-5.2 as a fallback. To regain access to gpt-5.3-codex, apply for trusted access: \
     https://chatgpt.com/cyber or learn more: https://developers.openai.com/codex/concepts/cyber-safety";

fn already_reported(shared: &Shared, params: &Value) -> bool {
    let mut state = shared.state.lock();
    let (Some(thread), Some(turn)) = (&state.thread, &state.turn) else { return false };
    if params["threadId"] != thread.0
        || state.usage.warning_for.as_ref() != Some(turn)
        || params.get("turnId").is_some_and(|id| *id != turn.0)
    {
        return false;
    }
    state.usage.warning_for = None;
    true
}

pub(super) async fn warning(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let body = match params["message"].as_str() {
        Some(message) if message != REROUTE_WARNING || !already_reported(shared, params) => {
            notice(NoticeLevel::Warning, message.into(), scope)
        }
        _ => EventBody::AgentOther { kind: "warning".into(), subagent: scope.parent.clone() },
    };
    shared.run.event(body, Some(raw)).await;
}

pub(super) async fn error(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let error = &params["error"];
    let message = error["message"].as_str().unwrap_or("Codex's request failed");
    let current = shared.state.lock().is_current_turn(scope.parent.as_ref(), params);
    if params["willRetry"] == true {
        if !current {
            return;
        }
        streaming::discard(shared, scope).await;
        // The live retry line belongs to the active root turn. A child's reconnect can't speak for it.
        if scope.parent.is_some() {
            return;
        }
        let retry = {
            let mut state = shared.state.lock();
            let retry = retrying(message, &error["codexErrorInfo"], state.retries);
            state.retries = retry.attempt;
            retry
        };
        shared.run.emit(AgentOutput::Retrying(retry)).await;
    } else if current && params["willRetry"] == false {
        // Codex repeats this error in turn/completed. Keep it in case only the notification says why.
        shared.state.lock().work(scope.parent.as_ref()).pending_error = TurnError::read(error);
    } else {
        shared.run.event(notice(NoticeLevel::Error, message.into(), scope), Some(raw)).await;
    }
}

fn notice(level: NoticeLevel, message: String, scope: &Scope) -> EventBody {
    EventBody::Notice { level, message, subagent: scope.parent.clone() }
}

/// Only the message has the count, as in "Reconnecting... 2/5". Without it, count the retries since the last reply.
fn retrying(message: &str, info: &Value, previous: u32) -> Retrying {
    let counts = message.split_whitespace().next_back().and_then(|word| word.split_once('/'));
    let counts = counts.and_then(|(attempt, of)| Some((attempt.parse::<u32>().ok()?, of.parse::<u32>().ok()?)));
    let (attempt, of) = match counts {
        Some((attempt, of)) if attempt > 0 && attempt <= of => (attempt, Some(of)),
        _ => (previous.saturating_add(1), None),
    };
    Retrying { run: None, attempt, of, status: connection(info).and_then(status), delay_ms: None }
}

fn connection(info: &Value) -> Option<&Value> {
    [
        "httpConnectionFailed",
        "responseStreamConnectionFailed",
        "responseStreamDisconnected",
        "responseTooManyFailedAttempts",
    ]
    .into_iter()
    .find_map(|name| info.get(name))
}

fn status(details: &Value) -> Option<u16> {
    u16::try_from(details["httpStatusCode"].as_u64()?).ok()
}

pub(super) enum TurnError {
    Request(RequestFailure),
    Other(String),
}

impl TurnError {
    fn read(error: &Value) -> Option<Self> {
        let message = error["message"].as_str().filter(|text| !text.trim().is_empty())?;
        let info = &error["codexErrorInfo"];
        if info == "other"
            && let Some(failure) = super::credential::failure(message)
        {
            return Some(Self::Request(failure));
        }
        let (message, kind, http_status) = if matches!(info.as_str(), Some("other" | "badRequest"))
            && let Some(refusal) = refusal(message)
        {
            refusal
        } else if let Some(kind) = request_kind(info) {
            (message.to_owned(), kind, connection(info).and_then(status))
        } else {
            return Some(Self::Other(message.to_owned()));
        };
        Some(Self::Request(RequestFailure { http_status, message, kind, resets_at_ms: None }))
    }

    pub(super) fn take(work: &mut Work, turn: &Value) -> Option<Self> {
        let notified = work.pending_error.take();
        if turn["status"] != "failed" {
            return None;
        }
        Self::read(&turn["error"]).or(notified)
    }

    pub(super) fn event(self, subagent: Option<SubagentId>) -> EventBody {
        match self {
            Self::Request(failure) => EventBody::RequestFailed { subagent, failure, again: None, tries: Vec::new() },
            Self::Other(message) => EventBody::Notice { level: NoticeLevel::Error, message, subagent },
        }
    }
}

/// Codex can put the whole response in the message. Some providers give only the HTTP status and no error type.
fn refusal(message: &str) -> Option<(String, FailureKind, Option<u16>)> {
    let body: Value = serde_json::from_str(message).ok()?;
    let error = &body["error"];
    let code = body["status"].as_u64().and_then(|n| u16::try_from(n).ok()).filter(|n| (400..=599).contains(n));
    let bad_request = code == Some(400);
    let reason = error["message"].as_str().unwrap_or_default().trim();
    if (bad_request || body.get("status").is_none())
        && error["code"] == "subscription_sharing_unsupported_capability"
        && error["param"] == "input"
    {
        let words = if reason.is_empty() { "The service rejected an unsupported input item." } else { reason };
        return Some((words.to_owned(), FailureKind::UnsupportedInput, code));
    }
    if !error.is_object() || (!bad_request && error["type"] != "invalid_request_error") {
        return None;
    }
    if bad_request && (reason.is_empty() || reason.eq_ignore_ascii_case("Bad Request")) {
        return Some((
            "Bad Request (HTTP 400). If it happens again, right-click the chat tab, choose Restart agent and try again."
                .into(),
            FailureKind::Refused,
            code,
        ));
    }
    (!reason.is_empty()).then(|| (reason.to_owned(), FailureKind::Refused, code))
}

/// Only errors of a request to the model get a Retry card. A sandbox or thread error belongs to the turn.
fn request_kind(info: &Value) -> Option<FailureKind> {
    let kind = match info.as_str() {
        Some("usageLimitExceeded" | "rateLimitExceeded" | "sessionBudgetExceeded") => FailureKind::Limit,
        Some("apiKeySpendLimitExceeded" | "projectSpendLimitExceeded" | "organizationSpendLimitExceeded") => {
            FailureKind::Account
        }
        Some("unauthorized") => FailureKind::SignIn,
        Some("serverOverloaded" | "flexUnavailable" | "policyCapacityUnavailable") => FailureKind::Overloaded,
        Some("internalServerError") => FailureKind::ServerError,
        Some("badRequest" | "modelNotFound" | "contextWindowExceeded") => FailureKind::Refused,
        None => match status(connection(info)?) {
            Some(401) => FailureKind::SignIn,
            Some(429) => FailureKind::Limit,
            Some(503) => FailureKind::Overloaded,
            Some(500..=599) => FailureKind::ServerError,
            Some(400..=499) => FailureKind::Refused,
            _ => FailureKind::Unknown,
        },
        _ => return None,
    };
    Some(kind)
}

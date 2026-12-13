use protocol::capability::Report;
use protocol::capability::account::Limit;
use protocol::capability::output::{RerouteLasts, RerouteReason, Rerouted};
use protocol::event::{EventBody, TokenUsage};
use protocol::model::{ContextUsage, LimitWindow, ModelName, UsageLimit};
use serde::Deserialize;
use serde_json::Value;

use super::running::Shared;
use super::state::TurnId;
use super::subagents::Scope;
use crate::{AgentError, AgentOutput};

#[derive(Default)]
pub(super) struct Usage {
    /// Codex can repeat a thread total when resuming or compacting.
    thread_total: Option<TokenUsage>,
    pub(super) model: Option<ModelName>,
    pub(super) warning_for: Option<TurnId>,
    models: Vec<ModelName>,
    tokens: Option<TokenUsage>,
}

impl Usage {
    pub(super) fn answered(&mut self) {
        if let Some(model) = &self.model
            && !self.models.contains(model)
        {
            self.models.push(model.clone());
        }
    }

    fn update(&mut self, usage: &Value) {
        let total = counts(&usage["total"]);
        let before = std::mem::replace(&mut self.thread_total, total);
        // A resumed thread can start with its former usage already in the first total we see.
        let request = total.zip(before).and_then(|(now, then)| increase(now, then)).or_else(|| counts(&usage["last"]));
        if let Some(request) = request
            && request != TokenUsage::default()
        {
            self.answered();
            self.tokens = Some(self.tokens.unwrap_or_default() + request);
        }
    }

    /// A plan and the work after approval share one card. Keep the thread total across cards.
    pub(super) fn finish(&mut self) -> (Vec<ModelName>, Option<TokenUsage>) {
        self.model = None;
        self.warning_for = None;
        (std::mem::take(&mut self.models), self.tokens.take())
    }
}

/// Codex includes both cache counts in input and thinking in output.
fn counts(value: &Value) -> Option<TokenUsage> {
    let read = value["cachedInputTokens"].as_u64()?;
    let write = value.get("cacheWriteInputTokens").map_or(Some(0), Value::as_u64)?;
    Some(TokenUsage {
        input_tokens: value["inputTokens"].as_u64()?.checked_sub(read)?.checked_sub(write)?,
        output_tokens: value["outputTokens"].as_u64()?,
        cache_read_tokens: read,
        cache_write_tokens: write,
    })
}

fn increase(now: TokenUsage, then: TokenUsage) -> Option<TokenUsage> {
    Some(TokenUsage {
        input_tokens: now.input_tokens.checked_sub(then.input_tokens)?,
        output_tokens: now.output_tokens.checked_sub(then.output_tokens)?,
        cache_read_tokens: now.cache_read_tokens.checked_sub(then.cache_read_tokens)?,
        cache_write_tokens: now.cache_write_tokens.checked_sub(then.cache_write_tokens)?,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reroute {
    turn_id: TurnId,
    from_model: ModelName,
    to_model: ModelName,
    reason: String,
}

pub(super) async fn rerouted(shared: &Shared, params: &Value) -> Result<(), AgentError> {
    let reroute = Reroute::deserialize(params)?;
    let why = match reroute.reason.as_str() {
        "highRiskCyberActivity" => RerouteReason::Safety,
        _ => RerouteReason::Unknown,
    };
    let after_models = {
        let mut state = shared.state.lock();
        if state.turn.as_ref() != Some(&reroute.turn_id) {
            return Ok(());
        }
        state.usage.warning_for = (why == RerouteReason::Safety).then_some(reroute.turn_id);
        state.usage.model = Some(reroute.to_model.clone());
        state.usage.models.len() as u64
    };
    let report =
        Rerouted { from: reroute.from_model, to: reroute.to_model, after_models, why, lasts: RerouteLasts::Turn };
    shared.run.emit(AgentOutput::Report(Report::Rerouted(report))).await;
    Ok(())
}

/// The newest request's total is what the context holds, as Codex's own interface counts it. The agent's own goes
/// beside the log, since only the newest matters.
pub(super) async fn tokens(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let usage = &params["tokenUsage"];
    if scope.parent.is_none() {
        let mut state = shared.state.lock();
        if let Some(turn) = state.turn.as_ref().or(state.last_ended.as_ref())
            && params["turnId"].as_str() != Some(&turn.0)
        {
            return;
        }
        if state.turn.is_some() {
            state.usage.update(usage);
        } else {
            // Usage replayed on resume or received after the end belongs before the next turn.
            state.usage.thread_total = counts(&usage["total"]);
        }
    }
    let Some(used_tokens) = usage["last"]["totalTokens"].as_u64() else { return };
    if let Some(subagent) = &scope.parent {
        let body = EventBody::SubagentContext { subagent: subagent.clone(), tokens: used_tokens };
        shared.run.event(body, Some(raw)).await;
        return;
    }
    let Some(max_tokens) = usage["modelContextWindow"].as_u64() else { return };
    // Codex's window is its configuration's, which can be smaller than its model's, and it doesn't say which.
    let context = ContextUsage { used_tokens, max_tokens, model_tokens: None, max_set_by: None, parts: Vec::new() };
    shared.run.emit(AgentOutput::Report(Report::Context { context })).await;
}

/// A report rather than an event, since the limits are the account's and the hub keeps only the newest.
pub(super) async fn limits(shared: &Shared, params: &Value, scope: &Scope, raw: String) {
    let limits = limits_of(&params["rateLimits"]);
    if limits.is_empty() {
        let body = EventBody::AgentOther { kind: "account/rateLimits/updated".into(), subagent: scope.parent.clone() };
        shared.run.event(body, Some(raw)).await;
        return;
    }
    let limits = limits.iter().map(Limit::of).collect();
    shared.run.emit(AgentOutput::Report(Report::Limits { limits, every_models_week: false })).await;
}

/// `codex` is the account's limit on every model. Another ID is a model's own limit, which names no model a person
/// would know it by, so it's left out.
pub(super) fn limits_of(snapshot: &Value) -> Vec<UsageLimit> {
    if snapshot["limitId"].as_str().is_some_and(|id| id != "codex") {
        return Vec::new();
    }
    let mut limits: Vec<_> = [&snapshot["primary"], &snapshot["secondary"]].into_iter().filter_map(window).collect();
    limits.sort_by_key(|limit| limit.window);
    limits
}

fn window(window: &Value) -> Option<UsageLimit> {
    let kind = match window["windowDurationMins"].as_u64()? {
        300 => LimitWindow::FiveHours,
        10_080 => LimitWindow::SevenDays,
        _ => return None,
    };
    let used = window["usedPercent"].as_u64()?;
    Some(UsageLimit {
        window: kind,
        model: None,
        // More than all of it reads as all of it.
        used_percent: u8::try_from(used.min(100)).unwrap_or(100),
        resets_at_ms: window["resetsAt"].as_i64().map(|seconds| seconds.saturating_mul(1000)),
        heard_at_ms: None,
    })
}

use protocol::capability::Report;
use protocol::capability::output::{RerouteLasts, RerouteReason, Rerouted};
use protocol::event::{EventBody, TokenUsage};
use protocol::model::limits::{Amount, AtZero, Covers, Limit, LimitId, Standing};
use protocol::model::{ContextUsage, ModelName};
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
    let (limits, gone) = (limits_of(&params["rateLimits"]), gone_of(&params["rateLimits"]));
    if limits.is_empty() && gone.is_empty() {
        let body = EventBody::AgentOther { kind: "account/rateLimits/updated".into(), subagent: scope.parent.clone() };
        shared.run.event(body, Some(raw)).await;
        return;
    }
    // An update can leave out what hasn't changed.
    shared.run.emit(AgentOutput::Report(Report::AccountLimits { limits, complete: false, gone })).await;
}

const CREDITS: &str = "credits";

/// `codex` is the account's limit on every model. Another ID is a model's own limit, which names no model a person
/// would know it by, so it's left out.
fn of_the_account(snapshot: &Value) -> Option<&Value> {
    snapshot["limitId"].as_str().is_none_or(|id| id == "codex").then_some(snapshot)
}

/// The account's credits come after its windows.
pub(super) fn limits_of(snapshot: &Value) -> Vec<Limit> {
    let Some(snapshot) = of_the_account(snapshot) else { return Vec::new() };
    let mut limits: Vec<_> = [&snapshot["primary"], &snapshot["secondary"]].into_iter().filter_map(window).collect();
    limits.sort_by_key(|limit| limit.window_minutes);
    limits.extend(credits(&snapshot["credits"]));
    limits
}

/// The limits an update says the account no longer has: its credits, once it says there are none. An update that
/// says nothing of credits leaves a balance heard earlier as it was.
pub(super) fn gone_of(snapshot: &Value) -> Vec<LimitId> {
    let none = of_the_account(snapshot).is_some_and(|said| said["credits"]["hasCredits"].as_bool() == Some(false));
    none.then(|| CREDITS.into()).into_iter().collect()
}

/// What's left of the credits the account spends once a window is used up, to the nearest whole one as the CLI's own
/// interface rounds it. `None` for an account with none, and for a balance that isn't said or isn't a number.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a balance that's finite and not below none before it's cast, and one too large reads as the largest"
)]
fn credits(credits: &Value) -> Option<Limit> {
    if credits["hasCredits"].as_bool() != Some(true) {
        return None;
    }
    let left = if credits["unlimited"].as_bool() == Some(true) {
        "Unlimited".to_string()
    } else {
        let balance: f64 = credits["balance"].as_str()?.trim().parse().ok()?;
        if !balance.is_finite() || balance < 0.0 {
            return None;
        }
        written_counts::whole(balance.round() as u64)
    };
    Some(Limit {
        id: CREDITS.into(),
        label: Some("Credits".to_string()),
        group: None,
        amount: Amount::Balance { left, used_percent: None },
        window_minutes: None,
        resets_at_ms: None,
        covers: Covers::Account,
        // Nobody has seen a balance run out, so whether a chat stops then isn't known.
        at_zero: AtZero::Unknown,
        heard_at_ms: None,
        standing: Standing::Other,
    })
}

fn window(window: &Value) -> Option<Limit> {
    let minutes = u32::try_from(window["windowDurationMins"].as_u64()?).ok()?;
    // More than all of it reads as all of it.
    let used_percent = u8::try_from(window["usedPercent"].as_u64()?.min(100)).unwrap_or(100);
    let resets_at_ms = window["resetsAt"].as_i64().map(|seconds| seconds.saturating_mul(1000));
    crate::limits::of_the_account(minutes, used_percent, resets_at_ms)
}

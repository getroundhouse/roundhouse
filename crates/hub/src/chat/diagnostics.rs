use diagnostics::Entry;
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::event::{ChatEvent, EventBody, EventClock};
use protocol::model::{AccountId, AgentKind, ChatId, RunId};
use tracing::{debug, info};

/// Call after a new event commits.
pub(super) fn log_diagnostic(event: &ChatEvent, agent: AgentKind) {
    let occurred_at_ms = event.timing.map(|t| t.occurred_at_ms);
    let clock = event.timing.map(|t| match t.clock {
        EventClock::Hub => "hub",
        EventClock::Worker => "worker",
        EventClock::Unknown => "unknown",
    });
    let replayed = event.timing.map(|t| t.replayed);
    if let (Some(run), EventBody::RequestFailed { failure, subagent, .. }) = (event.run, &event.body) {
        info!(
            name: "chat.request_failed",
            chat_id = %event.chat_id,
            agent = agent.as_str(),
            run = run.get(),
            seq = event.seq.get(),
            recorded_at_ms = event.ts_ms,
            occurred_at_ms,
            clock,
            replayed,
            kind = ?failure.kind,
            http_status = failure.http_status,
            subagent = subagent.is_some(),
            "Recorded a failed model request"
        );
    }
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    if let Some(entry) = Entry::recorded(event) {
        let kind = entry.fact.kind();
        let count = entry.fact.blocks().len();
        let fields = (count == 0).then_some(&entry.fact);
        debug!(
            name: "chat.diagnostic",
            chat_id = %event.chat_id,
            seq = entry.seq.get(),
            run = entry.run.map(RunId::get),
            recorded_at_ms = entry.at_ms,
            occurred_at_ms,
            clock,
            replayed,
            kind,
            blocks = count,
            fact = ?fields,
            "Recorded a chat diagnostic"
        );
    }
}

/// `chat` is as it was once the run started, so it's on the account whose login that was given.
pub(super) fn log_plan_launch(chat: &ChatId, account: &AccountId, run: RunId, login: &SuppliedLogin) {
    if let SuppliedLogin { source: LoginSource::HubChatgpt, expires_at_ms } = login {
        info!(
            name: "login.plan_launch",
            chat_id = %chat,
            run = run.get(),
            account_id = %account,
            expires_at_ms,
            "Started the agent with access to a ChatGPT plan"
        );
    }
}

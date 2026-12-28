use diagnostics::Entry;
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::event::{EventBody, EventClock, SessionEvent};
use protocol::model::{AgentKind, RunId, Session};
use tracing::{debug, info};

/// Call after a new event commits.
pub(super) fn log_diagnostic(event: &SessionEvent, agent: AgentKind) {
    let occurred_at_ms = event.timing.map(|t| t.occurred_at_ms);
    let clock = event.timing.map(|t| match t.clock {
        EventClock::Hub => "hub",
        EventClock::Worker => "worker",
        EventClock::Unknown => "unknown",
    });
    let replayed = event.timing.map(|t| t.replayed);
    if let (Some(run), EventBody::RequestFailed { failure, subagent, .. }) = (event.run, &event.body) {
        info!(
            name: "session.request_failed",
            session_id = %event.session_id,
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
            name: "session.diagnostic",
            session_id = %event.session_id,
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
pub(super) fn log_plan_launch(chat: &Session, run: RunId, login: Option<&SuppliedLogin>) {
    if let (Some(SuppliedLogin { source: LoginSource::HubChatgpt, expires_at_ms }), Some(account)) =
        (login, chat.hub_account())
    {
        info!(
            name: "login.plan_launch",
            session_id = %chat.id,
            run = run.get(),
            account_id = %account,
            expires_at_ms,
            "Started the agent with access to a ChatGPT plan"
        );
    }
}

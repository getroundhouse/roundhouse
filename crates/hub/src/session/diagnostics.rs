use diagnostics::Entry;
use protocol::event::diagnostic::Report;
use protocol::event::{EventBody, EventClock, EventTiming, SessionEvent};
use protocol::model::RunId;
use tracing::{debug, info, warn};

use super::{Item, LiveSession, Origin};

impl LiveSession {
    /// Queue in the same order as worker output. A saturated reader can't hold up a credential reply.
    pub(crate) fn observe(&self, run: RunId, fact: Report) {
        let timing = self.hub().ok().map(|hub| EventTiming::hub(hub.now_ms()));
        if self.ingest.try_send(Item::Diagnostic { run, fact: Box::new(fact), timing }).is_err() {
            self.gaps.lock().insert(run);
            warn!(
                name: "session.diagnostic_dropped",
                session_id = %self.id,
                run = run.get(),
                "Couldn't queue a diagnostic"
            );
        }
    }

    pub(super) async fn record_diagnostic(&self, run: RunId, fact: Box<Report>, timing: Option<EventTiming>) {
        // Delivery can still see the run while its exit is ahead of the dispatch in the ingest queue.
        let dispatch = matches!(*fact, Report::PromptDispatched { .. });
        let origin = Origin::Run { run, current: false, numbered: None, timing };
        self.record_if(origin, EventBody::Diagnostic { fact }, |state| {
            !dispatch || state.agent.is_some_and(|agent| agent.run == run)
        })
        .await;
    }
}

/// Call after a new event commits. Recovery has no live session to supply the agent's name.
pub(super) fn log_diagnostic(event: &SessionEvent, live: Option<&LiveSession>) {
    let occurred_at_ms = event.timing.map(|t| t.occurred_at_ms);
    let clock = event.timing.map(|t| match t.clock {
        EventClock::Hub => "hub",
        EventClock::Worker => "worker",
        EventClock::Unknown => "unknown",
    });
    let replayed = event.timing.map(|t| t.replayed);
    if let Some(live) = live
        && let (Some(run), EventBody::RequestFailed { failure, subagent, .. }) = (event.run, &event.body)
    {
        info!(
            name: "session.request_failed",
            session_id = %event.session_id,
            agent = live.agent().as_str(),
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

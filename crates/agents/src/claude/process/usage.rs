use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use protocol::capability::Report;
use protocol::event::EventBody;
use protocol::model::limits::Limit;
use serde_json::json;
use tokio::sync::mpsc;
use tracing::{Instrument as _, debug};

use super::asking::{Over, Work, work};
use super::{Shared, control};
use crate::claude::usage::{lists_every_limit, usage_limits};
use crate::limits::Unsaid;
use crate::{AgentError, AgentOutput};

/// The line names only some of the account's limits.
pub(super) fn said(shared: &Shared, limits: Vec<Limit>) -> AgentOutput {
    if shared.confirmed.load(Ordering::SeqCst) {
        shared.usage.lock().heard(Instant::now());
    }
    AgentOutput::Report(Report::AccountLimits { limits, complete: false, gone: Vec::new() })
}

pub(super) fn after(shared: &Arc<Shared>, body: &EventBody, output: &mpsc::Sender<AgentOutput>) {
    let now = Instant::now();
    let Some(turn_ended) = asks_after(work(body)) else { return };
    // The CLI writes a `rate_limit_event` line only in a process's first turn, so one that hasn't said by the end of
    // that turn won't.
    if !shared.usage.lock().begin(!turn_ended, now) {
        return;
    }
    let (shared, output) = (shared.clone(), output.clone());
    let span = shared.run.span();
    tokio::spawn(
        async move {
            let answer = control(&shared, json!({"subtype": "get_usage"})).await;
            let complete = answer.as_ref().is_ok_and(lists_every_limit);
            report(&shared, &output, answer.map(|reply| usage_limits(&reply)), complete).await;
        }
        .instrument(span),
    );
}

/// `Some` with whether a turn ended, if `work` is a reason to ask. A subagent's writing is one, since the agent may
/// write nothing for as long as one works.
fn asks_after(work: Work) -> Option<bool> {
    match work {
        Work::TurnEnded => Some(true),
        Work::Wrote { .. } => Some(false),
        Work::Started | Work::Other => None,
    }
}

/// Waits for room, then sends under the lock, as the context's report does.
async fn report(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    answer: Result<Vec<Limit>, AgentError>,
    complete: bool,
) {
    let Ok(room) = output.reserve().await else { return };
    if let Err(e) = &answer {
        debug!(name: "claude.limits_unsaid", error = %e, "An agent didn't say what's left of its account's limits");
    }
    let mut watch = shared.usage.lock();
    if let Some(limits) = watch.answered(heard(answer)) {
        room.send(AgentOutput::Report(Report::AccountLimits { limits, complete, gone: Vec::new() }));
    }
}

/// An answer with no limits is one that didn't say this time, as for an account the CLI has none to tell of just now,
/// so what was heard earlier is kept.
fn heard(answer: Result<Vec<Limit>, AgentError>) -> Result<Vec<Limit>, Unsaid> {
    match answer {
        Ok(limits) if limits.is_empty() => Err(Unsaid::ThisTime),
        Ok(limits) => Ok(limits),
        Err(e) if Over::after(&e).is_some() => Err(Unsaid::Ever),
        Err(_) => Err(Unsaid::ThisTime),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_agent_or_a_subagent_writes_and_a_turns_end_are_reasons_to_ask() {
        assert_eq!(asks_after(Work::Wrote { subagent: false }), Some(false));
        assert_eq!(asks_after(Work::Wrote { subagent: true }), Some(false), "the agent may write nothing meanwhile");
        assert_eq!(asks_after(Work::TurnEnded), Some(true));
        assert_eq!(asks_after(Work::Started), None, "its first turn may still say by itself");
    }

    #[test]
    fn only_an_answer_that_names_a_limit_is_one_to_report_and_only_an_unknown_request_ends_asking() {
        let week: Vec<Limit> = crate::limits::of_the_account(10_080, 4, None).into_iter().collect();

        assert_eq!(heard(Ok(week.clone())), Ok(week));
        assert_eq!(heard(Ok(Vec::new())), Err(Unsaid::ThisTime), "what was heard earlier is kept");
        assert_eq!(heard(Err(AgentError::UnknownRequest("get_usage".into()))), Err(Unsaid::Ever));
        assert_eq!(heard(Err(AgentError::Refused("Internal error".into()))), Err(Unsaid::ThisTime));
    }
}

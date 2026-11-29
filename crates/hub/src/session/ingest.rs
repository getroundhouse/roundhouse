//! Taking in what the agent sends.

use std::sync::Arc;

use protocol::attachment::NewAttachment;
use protocol::capability::approvals::{ApprovalMode, Asks, Decision, Remember, Request};
use protocol::event::{CompactionOutcome, EventBody, ExitReason};
use protocol::model::{ApprovalId, RunId};
use protocol::tail::{Retrying, StreamDelta, Tail};
use tokio::sync::mpsc;
use tracing::{Instrument as _, error, warn};

use super::{Item, LiveItem, LiveSession, Origin, publish};
use crate::store::cancelled_approval;
use crate::worker_link::WorkerLinkId;

pub(crate) async fn run_ingest(session: Arc<LiveSession>, mut items: mpsc::Receiver<Item>) {
    while let Some(item) = items.recv().await {
        match item {
            Item::Event { run, seq, .. } | Item::Report { run, seq, .. } if session.recorded_already(run, seq) => {}
            Item::Event { run, body, raw, attachments, seq } => {
                ingest_event(&session, run, *body, raw, attachments, seq).await;
            }
            Item::Delta { run, delta } => session.apply_delta(run, delta),
            Item::Tail { run, tail } => session.take_tail(run, tail),
            Item::Retrying { run, retrying } => session.retrying(run, retrying),
            Item::Report { run, report, .. } => session.take_report(run, report).await,
            Item::AgentLost { link, reason } => {
                session.agent_lost(link, reason).await;
            }
            Item::PickupDue { wait } => session.no_pickup(wait).await,
            Item::Flush(done) => {
                let _ = done.send(());
            }
            Item::End => break,
        }
    }
}

async fn ingest_event(
    session: &Arc<LiveSession>,
    run: RunId,
    body: EventBody,
    raw: Option<String>,
    attachments: Vec<NewAttachment>,
    numbered: Option<u64>,
) {
    // Said in the log only by a worker of a build from before its adapters said the account's limits in a report, and
    // taken in as that report is, since the log no longer keeps them. A worker of protocol 6 sends it until the hub
    // stops speaking that version.
    if let EventBody::AgentLimits { limits } = body {
        // Heard as the hub takes it in, as a report is.
        session.heard_limits(run, limits, false, crate::store::now_ms());
        return;
    }
    if !attachments.is_empty()
        && let Ok(hub) = session.hub()
    {
        hub.keep_from_agent(&session.id, attachments).await;
    }
    let current = session.state.lock().agent.is_some_and(|agent| agent.run == run);
    follow(session, run, current, &body).await;
    let body = session.with_waits(body).await;
    let origin = Origin::Run { run, current, numbered };
    if current && let Some(approval_id) = allowed_by_the_hub(session, &body) {
        allow(session, origin, (body, raw), approval_id).await;
        return;
    }
    let stale_approval = if let EventBody::ApprovalRequested { approval_id, .. } = &body
        && !current
    {
        Some(approval_id.clone())
    } else {
        None
    };
    if let Err(e) = session.record(origin, body, raw).await {
        error!(name: "session.output_unrecorded", session_id = %session.id, error = %e, "Couldn't record agent output");
    }
    if let Some(approval_id) = stale_approval {
        session.record_or_log(Origin::Hub, cancelled_approval(approval_id)).await;
    }
}

/// The ID of the request in `body`, if the hub allows it itself, as [`the_hub_allows`] says.
fn allowed_by_the_hub(session: &LiveSession, body: &EventBody) -> Option<ApprovalId> {
    let EventBody::ApprovalRequested { approval_id, request, .. } = body else { return None };
    let mode = session.state.lock().settings.mode;
    let set_to = session.hub().is_ok_and(|hub| hub.allows_asked_in_full_access());
    the_hub_allows(mode, request, set_to).then(|| approval_id.clone())
}

/// Whether the hub allows `request` itself, in a session in `mode`, when its settings are `set_to`: a call asked about
/// with full access, which comes whatever the mode, as Claude's CLI asks before a command it can't check. Anything
/// else is the person's to decide whatever the settings say, and so is anything asked in plan mode. The hub decides
/// this, and not an agent's adapter, since every agent's requests reach the hub and the setting is the hub's.
pub(super) fn the_hub_allows(mode: ApprovalMode, request: &Request, set_to: bool) -> bool {
    set_to && mode.is_full_access() && matches!(request.asks, Asks::Call { .. })
}

/// Records the request `asked`, which is `approval_id`, with the hub's decision allowing it, and passes that on to the
/// agent. It's passed on from a task of its own, since the agent's worker replies on the connection whose events this
/// task takes in, and waits for this task when there are many, so waiting for the reply here could leave each waiting
/// on the other.
async fn allow(
    session: &Arc<LiveSession>,
    origin: Origin,
    asked: (EventBody, Option<String>),
    approval_id: ApprovalId,
) {
    let allowed = Decision::Allow { remember: Remember::Once };
    let answer = EventBody::ApprovalResolved {
        approval_id: approval_id.clone(),
        decision: Some(Box::new(allowed.clone())),
        by_setting: true,
    };
    if let Err(e) = session.record_answered(origin, asked, answer).await {
        error!(
            name: "session.allowed_unrecorded",
            session_id = %session.id,
            error = %e,
            "Couldn't record a tool's use the hub allowed"
        );
        return;
    }
    let session = session.clone();
    tokio::spawn(
        async move {
            if let Err(e) = session.pass_on(approval_id, allowed).await {
                warn!(
                    name: "session.allowed_undelivered",
                    session_id = %session.id,
                    error = %e,
                    "Couldn't pass on a tool's use the hub allowed"
                );
            }
        }
        .in_current_span(),
    );
}

/// What the session does about an event from the agent of `run` before it's recorded, `current` if that's the agent
/// it has now.
async fn follow(session: &Arc<LiveSession>, run: RunId, current: bool, body: &EventBody) {
    match body {
        EventBody::AgentInit { .. } => {
            if current {
                session.launched(run);
            }
        }
        // What the cache held is no longer the conversation, and the next request writes the summary.
        EventBody::AgentCompacted { outcome: CompactionOutcome::Compacted { .. }, .. } if current => {
            session.cache_holds(None).await;
        }
        EventBody::AgentExited { .. } => {
            if current {
                session.state.lock().agent = None;
            }
            session.cancel_approvals(Some(run)).await;
        }
        EventBody::UserPrompt { .. }
        | EventBody::CompactionAsked { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::OwnTurn(_)
        | EventBody::AgentLimits { .. }
        | EventBody::Assistant { .. }
        | EventBody::AgentUser { .. }
        | EventBody::TurnEnded { .. }
        | EventBody::ApprovalRequested { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::Notice { .. }
        | EventBody::RequestFailed { .. }
        | EventBody::AgentMode { .. }
        | EventBody::SubagentStarted { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::SubagentEnded { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        | EventBody::AgentCompacting { .. }
        | EventBody::AgentCompacted { .. }
        | EventBody::CacheExpired { .. }
        | EventBody::ConversationStarted { .. }
        | EventBody::Unknown => {}
    }
}

impl LiveSession {
    /// Only the current run's live output reaches anyone. A replaced agent's is dropped here, so it
    /// can't appear beside its replacement's.
    fn apply_delta(&self, run: RunId, mut delta: StreamDelta) {
        let mut state = self.state.lock();
        if state.agent.is_none_or(|agent| agent.run != run) {
            return;
        }
        delta.run = Some(run);
        state.tail.apply(&delta);
        publish(&mut state, LiveItem::Delta(delta));
    }

    /// Takes what the agent of `run` is writing from what its worker kept of it, in place of what this hub heard. Only
    /// the current run's reaches anyone, as with its deltas.
    fn take_tail(&self, run: RunId, mut tail: Tail) {
        let mut state = self.state.lock();
        if state.agent.is_none_or(|agent| agent.run != run) {
            return;
        }
        // The worker keeps the line said for the agent until its adapter closes the wait, which it may not have yet
        // after the mode ended, but nobody is listening for it.
        if state.interaction.is_typing() {
            tail.covering = None;
        }
        state.tail.replace_run(run, tail);
        publish(&mut state, LiveItem::Rewritten);
    }

    /// The agent of `run` is trying a failed request again. Only the current run's reaches anyone, as with its deltas,
    /// and each subscriber is sent the tail whole, since no delta says it.
    fn retrying(&self, run: RunId, retrying: Retrying) {
        let mut state = self.state.lock();
        if state.agent.is_none_or(|agent| agent.run != run) {
            return;
        }
        state.tail.retrying(run, retrying);
        publish(&mut state, LiveItem::Rewritten);
    }

    /// Closes open approvals that nobody can answer now: those from `run`, or all if it's `None`.
    pub(crate) async fn cancel_approvals(&self, run: Option<RunId>) {
        let open: Vec<ApprovalId> = {
            let state = self.state.lock();
            let from_this_run = |asked_by: Option<RunId>| run.is_none_or(|run| asked_by.is_none_or(|by| by == run));
            state.progress.approvals.iter().filter(|(_, by)| from_this_run(**by)).map(|(id, _)| id.clone()).collect()
        };
        for approval_id in open {
            self.record_or_log(Origin::Hub, cancelled_approval(approval_id)).await;
        }
    }

    /// Whether the session has recorded this already, as [`heard_before`] says.
    fn recorded_already(&self, run: RunId, seq: Option<u64>) -> bool {
        seq.is_some_and(|seq| heard_before(&mut self.state.lock().recorded, run, seq))
    }

    /// Reports that the agent is gone, unless a newer one has already replaced it.
    /// Whether it was, so the caller knows what it recorded.
    pub(crate) async fn agent_lost(&self, link: WorkerLinkId, reason: ExitReason) -> bool {
        let lost = {
            let mut state = self.state.lock();
            let lost = state.agent.filter(|agent| agent.link == link);
            if lost.is_some() {
                state.agent = None;
                // Nothing's left to stop.
                state.pending_stop = None;
            }
            lost
        };
        if let Some(lost) = lost {
            self.cancel_approvals(None).await;
            // Its agent went with its worker, so it can't say it dropped what it hadn't taken. What it hadn't been handed
            // is still waiting, for the next agent.
            let untaken = self.state.lock().handed_untaken();
            for prompt in untaken {
                self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt }).await;
            }
            let body = EventBody::AgentExited { reason, code: None, signal: None, stderr_tail: vec![] };
            self.record_or_log(Origin::Run { run: lost.run, current: true, numbered: None }, body).await;
        }
        lost.is_some()
    }

    /// Interrupts the session, whose agent isn't on its workspace's worker, which the hub has reached again, whether an
    /// earlier hub left it or its connection dropped: its open approvals are cancelled, and the prompts its agent hadn't
    /// taken are dropped. Then its agent's exit is recorded for `reason`, which says whether it was the hub's restart or
    /// the worker's loss, which leaves a session whose only work is a wait that the hub
    /// keeps, `waiting`, still at work in the background.
    pub(crate) async fn interrupted_with_no_agent(&self, waiting: bool, reason: ExitReason) {
        // It's not on the worker, so the next prompt starts one rather than finding this one lost.
        {
            let mut state = self.state.lock();
            state.agent = None;
            state.pending_stop = None;
        }
        self.cancel_approvals(None).await;
        let untaken = self.state.lock().handed_untaken();
        for prompt in untaken {
            self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt }).await;
        }
        if waiting {
            self.outlive_this_hub().await;
        }
        let body = EventBody::AgentExited { reason, code: None, signal: None, stderr_tail: vec![] };
        self.record_or_log(Origin::Hub, body).await;
    }

    /// Lets go of its agent if it's on the worker `link`, which the hub is about to stop with nothing at work, to
    /// replace it. The agent's exit is then of one the session has moved on from, so it changes nothing, even if a
    /// prompt is recorded first, and the next prompt starts an agent on the next worker, which resumes the
    /// conversation. Returns the run it let go of, which no longer speaks for the session, so the caller lets go of what
    /// it kept, since its exit may never reach the hub.
    pub(crate) fn let_go_of_agent_on(&self, link: WorkerLinkId) -> Option<RunId> {
        let mut state = self.state.lock();
        let let_go = state.agent.filter(|agent| agent.link == link)?;
        state.agent = None;
        Some(let_go.run)
    }
}

/// Whether what the worker numbered `seq`, from the agent `run`, is at or before `recorded`, the last the session took
/// in, which a worker sends again to a hub that connects to it until a hub says it has recorded it. Otherwise it's the
/// last from then on, since a worker numbers what it sends in order, and the session takes it in in that order. What
/// another run sent is never the same.
pub(super) fn heard_before(recorded: &mut Option<(RunId, u64)>, run: RunId, seq: u64) -> bool {
    if recorded.is_some_and(|(recorded_run, through)| recorded_run == run && seq <= through) {
        return true;
    }
    *recorded = Some((run, seq));
    false
}

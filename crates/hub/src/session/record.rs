use std::sync::Arc;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, HubNotice};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{
    ClientMessageId, Interaction, InteractionMode, RunCapabilities, RunId, Session, SubagentId, Title,
};
use protocol::tail::Tail;
use tracing::{error, info};

use super::conversation::{left_conversation, set_interaction};
use super::progress::{Next, Step};
use super::{LiveItem, LiveSession, LiveState, Origin, publish};
use crate::hub::{Hub, Keeper};
use crate::store::{Appended, SessionChange, TurnEdge};

fn sent_as(body: &EventBody) -> Option<&ClientMessageId> {
    let (EventBody::UserPrompt { client_msg_id, .. } | EventBody::CompactionAsked { client_msg_id, .. }) = body else {
        return None;
    };
    client_msg_id.as_ref()
}

impl LiveSession {
    /// Commits to the log first, so nothing is seen that isn't durable, then updates live state.
    /// One at a time: both tasks record, and status has to change in the same order as the log.
    pub(crate) async fn record(
        &self,
        origin: Origin,
        body: EventBody,
        raw: Option<String>,
    ) -> Result<(SessionEvent, bool), ApiError> {
        self.record_unless(origin, body, raw, |_| None).await
    }

    /// Asked in the same order as everything is recorded, so nothing recorded meanwhile can make its answer wrong. A
    /// prompt recorded again under its `client_msg_id` returns the first, as a duplicate.
    pub(super) async fn record_unless(
        &self,
        origin: Origin,
        body: EventBody,
        raw: Option<String>,
        refused: impl FnOnce(&LiveState) -> Option<ApiError>,
    ) -> Result<(SessionEvent, bool), ApiError> {
        let _in_order = self.recording.lock().await;
        self.record_in_order(origin, body, raw, |state| refused(state).map_or(Ok(Admitted::default()), Err)).await
    }

    /// `settings` are saved in the same commit, so no hub that stops between two writes can leave the record in a mode
    /// the log never says it changed to.
    pub(super) async fn record_settings(
        &self,
        body: EventBody,
        settings: Settings,
        title: Option<Title>,
    ) -> Result<(), ApiError> {
        let _in_order = self.recording.lock().await;
        let admitted = Admitted { settings: Some(settings), title, ..Admitted::default() };
        self.record_in_order(Origin::Hub, body, None, |_| Ok(admitted)).await?;
        Ok(())
    }

    /// Records `body`, for a caller that holds `recording` already, so it can decide what to record from what
    /// everything recorded before it left.
    pub(super) async fn record_in_order(
        &self,
        origin: Origin,
        body: EventBody,
        raw: Option<String>,
        admit: impl FnOnce(&LiveState) -> Result<Admitted, ApiError>,
    ) -> Result<(SessionEvent, bool), ApiError> {
        let hub = self.hub()?;
        let run = origin.run();
        let (Step { body, mut change, next, waits }, still_current, admitted, mode_held) = {
            let state = self.state.lock();
            let admitted = admit(&state)?;
            // The current agent saying it, which only a running one can, or the hub with one running.
            let agent = state.agent.is_some() || run.is_some();
            let still_current = run.is_some() && state.agent.map(|agent| agent.run) == run;
            (state.progress.step(origin, body, agent), still_current, admitted, state.settings.mode)
        };
        if admitted.interaction.is_some() {
            change.interaction = admitted.interaction;
        }
        note_recorded(origin, &mut change);
        if origin.speaks_for_session() {
            if let EventBody::AgentInit { agent_session_id, .. } = &body {
                change.initialized = Some(crate::store::Initialized { conversation: agent_session_id.clone() });
            }
            // Only while its run is still the session's, as of now, so a run whose exit was taken in since has no
            // claims on the record for its exit to take off. From then the record holds the mode it says.
            if still_current {
                change.claims = claims_of(run, &body);
                let said = mode_said(&body).filter(|said| *said != mode_held);
                change.settings = said.map(|mode| Settings { mode: Some(mode), ..Settings::default() });
            }
        }
        if admitted.settings.is_some() {
            change.settings = admitted.settings;
            change.title = admitted.title;
        }
        let made = Made::of(&change, waits);
        let id = self.id.clone();
        let client_msg_id = sent_as(&body).cloned();
        let mut appended = hub
            .committing(move |store| {
                store.append(&id, run, &body, raw.as_deref(), client_msg_id.as_ref(), Some(change))
            })
            .await?;
        if appended.duplicate {
            return Ok((appended.event, true));
        }
        if let (Some(run), EventBody::RequestFailed { failure, subagent, .. }) = (run, &appended.event.body) {
            info!(
                name: "session.request_failed",
                session_id = %self.id,
                agent = self.agent.as_str(),
                run = run.get(),
                seq = appended.event.seq.get(),
                recorded_at_ms = appended.event.ts_ms,
                kind = ?failure.kind,
                subagent = subagent.is_some(),
                "Recorded a failed model request"
            );
        }
        let told = std::mem::take(&mut appended.told);
        self.after_commit(&hub, vec![(origin, &appended, next)], made).await;
        hub.after_judging(told).await;
        if let Some(archive) = appended.archive {
            hub.archive_after_turn(self.id.clone(), archive);
        }
        Ok((appended.event, false))
    }

    /// Records a request and its answer in one commit, so nobody is told it's waiting, since nobody is, as
    /// [`super::progress::Progress::step_answered`] says.
    pub(crate) async fn record_answered(
        &self,
        origin: Origin,
        (request, raw): (EventBody, Option<String>),
        answer: EventBody,
    ) -> Result<(), ApiError> {
        let _in_order = self.recording.lock().await;
        let hub = self.hub()?;
        let [asked, answered] = self.state.lock().progress.step_answered(request, answer);
        let mut change = asked.change;
        note_recorded(origin, &mut change);
        let made = Made::of(&change, asked.waits || answered.waits);
        let (id, run) = (self.id.clone(), origin.run());
        let (request, answer) = (asked.body, answered.body);
        let mut both = hub
            .blocking(move |store| store.append_answered(&id, run, (&request, raw.as_deref()), &answer, change))
            .await?;
        let told = both.each_mut().map(|appended| std::mem::take(&mut appended.told));
        let [request, answer] = &both;
        self.after_commit(&hub, vec![(origin, request, asked.next), (Origin::Hub, answer, answered.next)], made).await;
        for told in told {
            hub.after_judging(told).await;
        }
        Ok(())
    }

    /// Those following the log are told once for each run of events from the agent or the same subagent, at the newest,
    /// so they read them together.
    async fn after_commit(&self, hub: &Arc<Hub>, recorded: Vec<(Origin, &Appended, Next)>, made: Made) {
        let appended: Vec<&Appended> = recorded.iter().map(|(_, appended, _)| *appended).collect();
        let (ready, turn_ended, between_turns, left, mode_changed, answered) = {
            let mut state = self.state.lock();
            let was_ready = state.ready_for_queue();
            let (was_in_turn, stood) = (state.progress.status.in_turn(), state.stands());
            let asked = !state.progress.approvals.is_empty();
            let (had, was) = (state.interaction.device().map(|had| had.id.clone()), state.interaction.mode());
            take_all(&mut state, recorded);
            for item in &appended {
                if let EventBody::ApprovalResolved { approval_id, decision: None, .. } = &item.event.body {
                    state.project_changes.remove(approval_id);
                }
            }
            if let Some(settings) = &made.settings {
                state.settings = state.settings.clone().changed(settings);
            }
            let turn_ended = was_in_turn && !state.progress.status.in_turn();
            let left = left_conversation(had.as_ref(), &state.interaction);
            let mode_changed = state.interaction.mode() != was;
            let ready = !was_ready && state.ready_for_queue();
            let after_the_turn = turn_ended && !state.after_the_turn.is_empty();
            let answered = asked && state.progress.approvals.is_empty() && state.progress.status.in_turn();
            (ready, after_the_turn, state.stands().between_turns_since(stood), left, mode_changed, answered)
        };
        if mode_changed {
            self.wake_the_mode();
        }
        // A prompt typed while the mode was on ended it, so what the device was reading out is settled.
        if left {
            self.settle_hearing(hub).await;
        }
        self.after_an_exit(hub, &appended).await;
        if appended.iter().any(|appended| matches!(appended.event.body, EventBody::UserPrompt { .. })) {
            self.clear_finished_todos(hub).await;
        }
        self.wake_between_turns(between_turns, turn_ended, ready);
        // What the hub queued while the agent waited on the person goes once they've answered.
        if answered {
            self.send_the_hubs_soon();
        }
        if made.waits {
            self.wait_for_pickup();
        }
        if made.changed {
            hub.work_changed();
            self.tell_cache_unless_working().await;
        }
        self.announce_recorded(hub, &appended, made.changed).await;
        self.tell_subagents(hub, &appended).await;
        if made.turn_ended {
            hub.read_pull_request_after_turn(&self.workspace_id);
            hub.read_lines_after_turn(&self.workspace_id);
        }
    }

    /// Tells clients of the session as `appended` left it, when it `changed` its status or more, of when the person
    /// was last active in its workspace, and of the accounts it used.
    async fn announce_recorded(&self, hub: &Arc<Hub>, appended: &[&Appended], changed: bool) {
        let by_the_person = appended.iter().any(|appended| appended.by_the_person);
        // A prompt sent while the agent works changes no status, but it does change when the person was last active.
        // The feed leaves out a copy whose revision didn't move, so one that took none costs only the read.
        if (changed || by_the_person || changed_beside_status(appended))
            && let Err(e) = self.announce(hub).await
        {
            error!(
                name: "session.status_untold",
                session_id = %self.id,
                error = %e,
                "Couldn't announce a change of status"
            );
        }
        if by_the_person {
            hub.announce_workspace(&self.workspace_id).await;
        }
        for account in appended.iter().filter_map(|appended| appended.account.clone()) {
            hub.notify(HubNotice::Account(account));
        }
    }

    /// Wakes what waits for the agent to be between turns, in the order it comes in: the tool servers to connect to
    /// again, if the agent is on no turn any more or has become idle, then what was kept for the turn's end, then
    /// what's queued.
    fn wake_between_turns(&self, on_none: bool, turn_ended: bool, ready: bool) {
        if on_none {
            self.wake_reconnects();
        }
        if turn_ended {
            self.wake_after_the_turn();
        }
        if ready {
            self.wake_queue();
        }
    }

    async fn tell_subagents(&self, hub: &Hub, appended: &[&Appended]) {
        let subagents: Vec<SubagentId> = appended.iter().flat_map(|appended| appended.subagents.clone()).collect();
        if !subagents.is_empty()
            && let Err(e) = hub.announce_subagents(self.id.clone(), subagents).await
        {
            error!(
                name: "session.subagent_untold",
                session_id = %self.id,
                error = %e,
                "Couldn't announce a change to a subagent"
            );
        }
    }

    async fn after_an_exit(&self, hub: &Hub, appended: &[&Appended]) {
        let exited = appended.iter().filter(|appended| matches!(appended.event.body, EventBody::AgentExited { .. }));
        for run in exited.filter_map(|appended| appended.event.run) {
            hub.keeper_went(Keeper::Run(run)).await;
        }
    }

    pub(crate) async fn announce(&self, hub: &Hub) -> Result<Session, ApiError> {
        hub.announce_session(self.id.clone()).await
    }

    pub(crate) async fn record_or_log(&self, origin: Origin, body: EventBody) {
        if let Err(e) = self.record(origin, body, None).await {
            error!(name: "session.event_unrecorded", session_id = %self.id, error = %e, "Couldn't record an event");
        }
    }
}

/// A question answered while another is open changes no status, but it takes any answer being typed to it. What the
/// agent waits on and has yet to take are on the record too, and a run's exit takes its claims off the record whatever
/// else it changes.
fn changed_beside_status(appended: &[&Appended]) -> bool {
    appended.iter().any(|appended| {
        matches!(appended.event.body, EventBody::ApprovalResolved { .. })
            || appended.untaken.is_some()
            || appended.approvals.is_some()
            || appended.dequeued
            || appended.claims_taken_off.is_some()
    })
}

struct Made {
    changed: bool,
    /// The settings the next launch starts with.
    settings: Option<Settings>,
    waits: bool,
    turn_ended: bool,
}

impl Made {
    fn of(change: &SessionChange, waits: bool) -> Self {
        let turn_ended = change.status.as_ref().is_some_and(|status| matches!(status.turn, TurnEdge::Ends(_)));
        Self { changed: !change.is_none(), settings: change.settings.clone(), waits, turn_ended }
    }
}

/// The session holds that run to them until it exits.
fn claims_of(run: Option<RunId>, body: &EventBody) -> Option<RunCapabilities> {
    run.zip(body.claims()).map(|(run, claims)| RunCapabilities::new(run, claims.clone()))
}

/// Commits with the event.
#[derive(Default)]
pub(super) struct Admitted {
    /// When the event changes it, as a prompt they type does.
    pub(super) interaction: Option<Interaction>,
    pub(super) settings: Option<Settings>,
    pub(super) title: Option<Title>,
}

/// If it's the agent saying it changed mode, or confirming a change.
fn mode_said(body: &EventBody) -> Option<ApprovalMode> {
    let EventBody::AgentMode { mode } = body else { return None };
    Some(*mode)
}

/// Notes the worker's number for the event, if it has one, in the change it's recorded with, so a hub that connects to
/// the worker again knows what it has.
fn note_recorded(origin: Origin, change: &mut SessionChange) {
    if let Origin::Run { run, numbered: Some(through), .. } = origin {
        change.recorded = Some((run, through));
    }
}

/// Tells subscribers once for each run of events from the agent or the same subagent, at the newest, as
/// [`LiveSession::after_commit`] says.
fn take_all(state: &mut LiveState, recorded: Vec<(Origin, &Appended, Next)>) {
    let mut ended_others = false;
    let mut recorded = recorded.into_iter().peekable();
    while let Some((origin, appended, next)) = recorded.next() {
        ended_others |= take(state, origin, appended, next);
        let subagent = &appended.event.subagent;
        if recorded.peek().is_none_or(|(_, after, _)| after.event.subagent != *subagent) {
            let seq = appended.event.seq;
            publish(state, LiveItem::Appended { seq, subagent: subagent.clone(), ended_others });
            ended_others = false;
        }
    }
}

/// Says whether the event ended streamed messages of the agent or of subagents other than the one it came from.
fn take(state: &mut LiveState, origin: Origin, appended: &Appended, next: Next) -> bool {
    let (seq, body, subagent) = (appended.event.seq, &appended.event.body, &appended.event.subagent);
    state.last_seq = seq;
    // Once the event changed it, the record holds the mode the event was recorded under: on, from the rule that turns
    // it on, with the device that rule names, and off, from a prompt typed while it was on.
    match (body, appended.event.interaction) {
        (EventBody::ConversationStarted { device }, _) => {
            set_interaction(state, Interaction::Conversation { device: Box::new(device.clone()) });
        }
        (_, InteractionMode::Typing) => {
            set_interaction(state, Interaction::Typing);
        }
        (_, InteractionMode::Conversation | InteractionMode::Unknown) => {}
    }
    if origin.speaks_for_session() {
        if let EventBody::AgentInit { agent_session_id, .. } = body {
            state.agent_opened = true;
            if let Some(id) = agent_session_id {
                state.agent_session_id = Some(id.clone());
            }
        }
        if let Some(claims) =
            claims_of(origin.run(), body).filter(|claims| state.agent.is_some_and(|a| a.run == claims.run))
        {
            state.capabilities = Some(claims);
        }
    }
    let others = |tail: &Tail| tail.messages.iter().filter(|message| message.subagent != *subagent).count();
    let others_before = others(&state.tail);
    state.tail.on_event(seq, origin.run(), body);
    let ended_others = others(&state.tail) < others_before;
    state.progress.take(next, seq, appended.event.ts_ms, appended.untaken.clone());
    ended_others
}

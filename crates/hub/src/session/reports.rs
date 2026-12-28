use std::sync::Arc;

use protocol::capability::Report;
use protocol::capability::output::Rerouted;
use protocol::capability::setup::ToolServerState;
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::event::{EventBody, ModelReroute};
use protocol::model::{Place, RunId};
use tracing::{debug, error};

use super::record::Admitted;
use super::{LiveSession, Origin};
use crate::hub::{
    Hub, Keeper, Kind, LimitsTold, SessionContext, SessionGoal, SessionKey, SessionTodos, SessionToolServers,
};

impl LiveSession {
    async fn wait_for_claims(&self, run: RunId) {
        // A worker can send reports before its launch reply. The launch holds configuring until those claims are in.
        let starting = {
            let state = self.state.lock();
            state.agent.is_some_and(|a| a.run == run) && state.run_claims().is_none()
        };
        if starting {
            drop(self.configuring.lock().await);
        }
    }

    /// Keeps what the run reports, unless the run doesn't claim what it needs. One this hub has nowhere to keep yet is
    /// dropped, as one it doesn't know is.
    pub(super) async fn take_report(
        self: &Arc<Self>,
        run: RunId,
        report: Report,
        numbered: Option<u64>,
        timing: Option<protocol::event::EventTiming>,
    ) {
        self.wait_for_claims(run).await;
        if !self.state.lock().run_claims().is_some_and(|claims| report.allowed(claims)) {
            return self.unclaimed(run, &report);
        }
        let Ok(hub) = self.hub() else { return };
        match report {
            Report::Context { context } => {
                self.agent_said::<SessionContext>(run, context).await;
                self.tell_cache_worth_telling().await;
            }
            Report::Goal { goal } => self.take_goal(run, goal).await,
            Report::Todos(todos) => self.agent_said::<SessionTodos>(run, todos).await,
            Report::ToolServers { servers } => {
                self.take_servers(run, servers).await;
                self.said_its_servers(run);
                self.wake_reconnects();
            }
            Report::ToolServerDetails { servers } => self.take_servers(run, servers).await,
            // Sent when the hub took it, by the hub's clock, less how long the model took to start answering.
            Report::Cache { request } => self.note_cache(run, request, hub.now_ms()).await,
            // Heard when the hub took it, by the hub's clock, as an event the agent said it in is timed.
            Report::AccountLimits { limits, complete, gone } => {
                self.heard_limits(run, LimitsTold { limits, complete, gone }, hub.now_ms());
            }
            Report::Covering(line) => self.covering(run, line),
            Report::Covered { wait } => self.covered(run, wait),
            Report::Rerouted(route) => self.rerouted(run, numbered, timing, route, hub.now_ms()).await,
            Report::Commands { .. }
            | Report::Skills { .. }
            | Report::Personas { .. }
            | Report::Styles { .. }
            | Report::Models { .. }
            | Report::Speed { .. }
            | Report::Aside { .. }
            | Report::ThinkingProgress { .. }
            | Report::TurnChanges { .. }
            | Report::Retrying(_)
            | Report::Retracted(_)
            | Report::Suggestion { .. }
            | Report::CallSummary(_)
            | Report::Notification { .. }
            | Report::CallProgress { .. }
            | Report::Verdict { .. }
            | Report::Denied(_)
            | Report::Rules { .. }
            | Report::Rewound { .. }
            | Report::RewindUndone
            | Report::FilesRestored { .. }
            | Report::WouldRestoreFiles { .. }
            | Report::Findings { .. }
            | Report::Reply { .. }
            | Report::TaskOutput { .. }
            | Report::Pruned { .. }
            | Report::InstructionFiles { .. }
            | Report::Hook(_)
            | Report::Credits(_)
            | Report::Outside { .. }
            | Report::Unknown => self.kept_nowhere(&report),
        }
    }

    async fn take_goal(&self, run: RunId, mut said: Option<Goal>) {
        if let Some(goal) = &mut said {
            goal.blocked_at = self.blocked_at(goal).await;
        }
        self.agent_said::<SessionGoal>(run, said).await;
    }

    /// The agent names the reply it stopped at once it has said it's blocked, so the chat has that already.
    async fn blocked_at(&self, goal: &Goal) -> Option<Place> {
        if goal.status != GoalStatus::Blocked || goal.reply.is_none() {
            return None;
        }
        let (id, target) = (self.id.clone(), goal.target());
        match self.hub().ok()?.blocking(move |store| store.blocked_goal(&id, &target)).await {
            Ok(event) => event.map(|event| event.place),
            Err(e) => {
                error!(name: "session.goal_unplaced", session_id = %self.id, error = %e, "Couldn't find where a goal was blocked");
                None
            }
        }
    }

    /// A change of model belongs at the point the agent reported it, even if the turn never finishes.
    async fn rerouted(
        &self,
        run: RunId,
        numbered: Option<u64>,
        timing: Option<protocol::event::EventTiming>,
        route: Rerouted,
        heard_at_ms: i64,
    ) {
        let _in_order = self.recording.lock().await;
        let after_ms = {
            let state = self.state.lock();
            if state.agent.map(|agent| agent.run) != Some(run) || !state.progress.status.in_turn() {
                return;
            }
            state
                .progress
                .turn_started_at_ms
                .and_then(|start| heard_at_ms.checked_sub(start))
                .and_then(|elapsed| u64::try_from(elapsed).ok())
        };
        let origin = Origin::Run { run, current: true, numbered, timing };
        let body = EventBody::ModelRerouted(ModelReroute {
            from: route.from,
            to: route.to,
            after_models: route.after_models,
            after_ms,
        });
        if let Err(e) = self.record_in_order(origin, body, None, |_| Ok(Admitted::default())).await {
            error!(name: "session.reroute_unrecorded", session_id = %self.id, error = %e, "Couldn't record a change of model");
        }
    }

    async fn take_servers(&self, run: RunId, mut servers: Vec<ToolServerState>) {
        self.mark_waiting(run, &mut servers);
        self.run_keeps_what_it_said::<SessionToolServers>(run, servers).await;
    }

    fn unclaimed(&self, run: RunId, report: &Report) {
        let needs = report.needs();
        debug!(
            name: "session.report_unclaimed",
            session_id = %self.id,
            %run,
            ?needs,
            "Dropping a report its run doesn't claim"
        );
    }

    /// Logs a report this hub keeps nowhere, by what it needs, since the report itself can hold what the agent said.
    fn kept_nowhere(&self, report: &Report) {
        let needs = report.needs();
        debug!(
            name: "session.report_kept_nowhere",
            session_id = %self.id,
            ?needs,
            "Dropping a report this hub keeps nowhere"
        );
    }

    /// Only the current run speaks for the session, which is asked as it's kept, so what a run said never lands after
    /// the run was replaced.
    async fn agent_said<K: Kind<Of = SessionKey>>(&self, run: RunId, said: K::Value) {
        let Ok(hub) = self.hub() else { return };
        let speaks = || self.speaks(run);
        let kept = hub.observation_read_while::<K>(self.observed_as(), said, hub.now_ms(), speaks);
        kept.await;
    }

    /// Keeps what the run said as the run's observation, so it goes with the run, as
    /// [`Self::run_keeps_its_tool_servers`] says.
    async fn run_keeps_what_it_said<K: Kind<Of = SessionKey>>(&self, run: RunId, said: K::Value) {
        let Ok(hub) = self.hub() else { return };
        let (of, keeper, now) = (self.observed_as(), Keeper::Run(run), hub.now_ms());
        let kept = hub.observation_said_by_while::<K>(of, keeper, said, now, || self.speaks(run));
        kept.await;
    }

    fn speaks(&self, run: RunId) -> bool {
        speaks_for_the_session(self.state.lock().agent.map(|agent| agent.run), run)
    }

    /// Makes the run the keeper of the session's tool servers, so they go with it as its exit is recorded. Those of
    /// the run before go now, as it starts, so a replaced run's late exit leaves those of the run after it.
    pub(crate) async fn run_keeps_its_tool_servers(&self, hub: &Hub, run: RunId) {
        hub.observation_kept_by::<SessionToolServers>(self.observed_as(), Keeper::Run(run)).await;
    }

    /// Clears the todo list if every recorded step is done or cancelled, as a new prompt starts. Unfinished steps stay
    /// across a steer prompt so the tray keeps showing the agent's plan.
    pub(crate) async fn clear_finished_todos(&self, hub: &Hub) {
        hub.observation_gone_if::<SessionTodos>(self.observed_as(), |list| list.items.is_empty() || list.is_finished())
            .await;
    }
}

impl LiveSession {
    pub(crate) fn observed_as(&self) -> SessionKey {
        SessionKey { workspace_id: self.workspace_id.clone(), session_id: self.id.clone() }
    }
}

/// A run that isn't the one going has been replaced or has exited, and what it says is of a conversation the session
/// has moved on from.
pub(super) fn speaks_for_the_session(current: Option<RunId>, run: RunId) -> bool {
    current == Some(run)
}

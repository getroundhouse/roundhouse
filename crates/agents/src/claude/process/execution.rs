//! What the agent is doing, by what the CLI has said, and reporting it.

use std::collections::HashSet;
use std::sync::Arc;

use protocol::capability::settings::Effort;
use protocol::event::{AgentRunState, EventBody};
use protocol::model::{AgentKind, ApprovalId, ClientMessageId, ModelName};
use serde_json::json;
use tokio::time::{Instant, timeout_at};

use super::Shared;
use super::compact::AskedToCompact;
use super::handoff::InFlight;
use crate::jsonrpc::REPLY_WAIT;
use crate::registry::Launch;
use crate::{Activity, AgentError, AgentForeground, HandoffOutcome, TurnId};

pub(super) struct Conversation {
    pub(super) settings: Settings,
    turn: Option<TurnId>,
    /// The agent's own approvals. A subagent's leave the agent free to work.
    asking: HashSet<ApprovalId>,
    cancelling: bool,
    pub(super) compacts: AskedToCompact,
    pub(super) handoff: Option<InFlight>,
}

/// What the CLI's turns run with, as last agreed.
pub(super) struct Settings {
    pub(super) agreed: Launch,
    /// The CLI was asked for another and hasn't answered, so it may have either.
    pub(super) model_in_doubt: bool,
    pub(super) effort_in_doubt: bool,
}

impl Settings {
    /// Whether the CLI has to be set to `model` for its turns to run on it.
    pub(super) fn needs_model(&self, model: &ModelName) -> bool {
        self.model_in_doubt || self.agreed.model != *model
    }

    pub(super) fn needs_effort(&self, effort: &Effort) -> bool {
        self.effort_in_doubt || self.agreed.effort != *effort
    }
}

impl Conversation {
    pub(super) fn new(launched: Launch) -> Self {
        Self {
            settings: Settings { agreed: launched, model_in_doubt: false, effort_in_doubt: false },
            turn: None,
            asking: HashSet::new(),
            cancelling: false,
            compacts: AskedToCompact::default(),
            handoff: None,
        }
    }

    pub(super) fn turn(&self) -> Option<&TurnId> {
        self.turn.as_ref()
    }

    /// The CLI doesn't name its turns, so one a prompt started has the `uuid` that prompt was sent with.
    pub(super) fn in_a_turn(&mut self, uuid: &str) -> TurnId {
        self.turn.get_or_insert_with(|| TurnId::from(uuid)).clone()
    }

    fn turn_over(&mut self) {
        self.turn = None;
        self.asking.clear();
        self.cancelling = false;
        self.compacts.turn_over();
    }

    pub(super) fn asked(&mut self, approval: &ApprovalId) {
        self.asking.insert(approval.clone());
    }

    pub(super) fn answered(&mut self, approval: &ApprovalId) {
        self.asking.remove(approval);
    }

    pub(super) fn takes_input(&self) -> bool {
        self.asking.is_empty() && !self.cancelling && !self.compacts.underway()
    }

    fn foreground(&self) -> AgentForeground {
        let turn = self.turn.clone();
        let activity = if !self.asking.is_empty() {
            Activity::WaitingApproval(turn)
        } else if turn.is_some() || self.compacts.underway() {
            Activity::Running(turn)
        } else {
            Activity::Idle
        };
        let selection = self.settings.agreed.selection(AgentKind::Claude);
        AgentForeground { activity, takes_input: self.takes_input(), selection }
    }
}

/// Reports the foreground if it has changed.
pub(super) async fn report(shared: &Shared) {
    shared.execution.report(&shared.run, || shared.state.lock().foreground()).await;
    shared.moved.send_replace(());
}

pub(super) async fn settled(shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
    let _saying = shared.covering.saying.lock().await;
    let closed = shared.covering.settled(&prompt, &outcome);
    shared.execution.settled(&shared.run, || shared.state.lock().foreground(), prompt, outcome).await;
    if let Some(closed) = closed {
        shared.run.emit(crate::AgentOutput::Report(closed)).await;
    }
}

/// What a line changes of the foreground.
#[derive(Clone, Copy)]
pub(super) enum Change {
    TurnStarted,
    TurnOver,
    /// Already noted, before the line was passed on.
    Approvals,
}

impl Change {
    /// `running` and `requires_action` change nothing, since a subagent's approval brings them with no turn of the
    /// agent's.
    pub(super) fn of(body: &EventBody) -> Option<Self> {
        if body.approval_change().is_some() {
            return Some(Self::Approvals);
        }
        // A turn the agent starts by itself begins with `init` alone.
        if matches!(body, EventBody::AgentInit { .. }) {
            return Some(Self::TurnStarted);
        }
        // A turn can fail with no result, and then only the CLI's being idle shows it's over.
        let over = matches!(body, EventBody::TurnEnded { .. } | EventBody::AgentState { state: AgentRunState::Idle });
        over.then_some(Self::TurnOver)
    }
}

/// Called once the line has been passed on, so a turn's end is heard before the agent is shown free.
pub(super) async fn changed(shared: &Shared, change: Change) {
    match change {
        Change::TurnStarted => drop(shared.state.lock().in_a_turn(&uuid::Uuid::new_v4().to_string())),
        Change::TurnOver => shared.state.lock().turn_over(),
        Change::Approvals => {}
    }
    report(shared).await;
}

/// Stops the turn, and drops the prompts the CLI has yet to take. Returns once the turn is over, since the CLI answers
/// before it has ended it.
pub(super) async fn cancel(shared: &Arc<Shared>) -> Result<(), AgentError> {
    let by = Instant::now() + REPLY_WAIT;
    let turn = {
        let mut state = shared.state.lock();
        state.cancelling = state.turn.is_some() || state.compacts.underway();
        state.turn.clone()
    };
    report(shared).await;
    let mut moved = shared.moved.subscribe();
    let over = |(): &()| {
        let state = shared.state.lock();
        shared.run.is_gone() || state.turn != turn || turn.is_none() && !state.compacts.underway()
    };
    let cancelled = timeout_at(by, async {
        super::control(shared, json!({"subtype": "interrupt", "cancel_queued": true})).await?;
        moved.wait_for(over).await.map(drop).map_err(|_| AgentError::Exited)
    });
    let cancelled = cancelled.await.unwrap_or(Err(AgentError::NoAnswer));
    shared.state.lock().cancelling = false;
    report(shared).await;
    if shared.run.is_gone() { Err(AgentError::Exited) } else { cancelled }
}

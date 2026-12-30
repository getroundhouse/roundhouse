//! What the agent is doing, by what the CLI has said, and reporting it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ApprovalId, ClientMessageId, ModelName};
use protocol::prompt::ModelSelection;
use serde_json::json;
use tokio::time::{Instant, timeout_at};

use super::Shared;
use super::compact::AskedToCompact;
use super::handoff::InFlight;
use crate::claude::approvals::Waiting;
use crate::jsonrpc::REPLY_WAIT;
use crate::registry::Launch;
use crate::{Activity, AgentError, AgentOutput, ExecutionReport, HandoffOutcome};

pub(super) struct Conversation {
    pub(super) settings: Settings,
    in_turn: bool,
    pub(super) waiting: HashMap<ApprovalId, Waiting>,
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
            in_turn: false,
            waiting: HashMap::new(),
            asking: HashSet::new(),
            cancelling: false,
            compacts: AskedToCompact::default(),
            handoff: None,
        }
    }

    pub(super) fn in_turn(&self) -> bool {
        self.in_turn
    }

    /// Claude sends both `started` and `init` for a new prompt, just `started` for a steer and just `init` for
    /// work it starts by itself.
    pub(super) async fn begin(&mut self, shared: &Shared) {
        if self.in_turn {
            return;
        }
        self.in_turn = true;
        let report = ExecutionReport::Begin {
            activity: self.activity(),
            takes_input: self.takes_input(),
            selection: self.selection(),
        };
        shared.run.emit(AgentOutput::Execution(report)).await;
    }

    /// Only a result ends the turn. The CLI can say `idle` after cancelling a prompt it never started.
    pub(super) async fn ended(&mut self, shared: &Shared) {
        self.in_turn = false;
        self.asking.clear();
        self.cancelling = false;
        self.report(shared).await;
        shared.finished.send_replace(());
    }

    pub(super) async fn compact_dropped(&mut self, shared: &Shared) {
        if !self.in_turn && !self.compacts.underway() {
            self.cancelling = false;
            self.report(shared).await;
            shared.finished.send_replace(());
        } else if self.takes_input() {
            self.report(shared).await;
        }
    }

    pub(super) fn asked(&mut self, approval: &ApprovalId) -> bool {
        self.asking.insert(approval.clone()) && self.asking.len() == 1
    }

    pub(super) fn answered(&mut self, approval: &ApprovalId) -> bool {
        self.asking.remove(approval) && self.asking.is_empty()
    }

    pub(super) fn takes_input(&self) -> bool {
        self.asking.is_empty() && !self.cancelling && !self.compacts.underway()
    }

    pub(super) fn selection(&self) -> ModelSelection {
        self.settings.agreed.selection(AgentKind::Claude)
    }

    fn activity(&self) -> Activity {
        if self.asking.is_empty() { Activity::Working } else { Activity::WaitingApproval }
    }

    pub(super) async fn report(&self, shared: &Shared) {
        let selection = self.selection();
        let takes_input = self.takes_input();
        let report = if self.in_turn {
            ExecutionReport::During { activity: self.activity(), takes_input, selection }
        } else {
            ExecutionReport::Between { takes_input, selection }
        };
        shared.run.emit(AgentOutput::Execution(report)).await;
    }

    /// Keep the conversation lock until the report is sent. Otherwise the CLI can settle an attempt while
    /// its sender is still reporting that the outcome is unknown.
    pub(super) async fn settled(&self, shared: &Shared, prompt: ClientMessageId, outcome: HandoffOutcome) {
        shared.run.emit(AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome })).await;
    }
}

/// The interrupt reply can precede the result. Subscribe before sending so even a turn followed immediately
/// by another wakes this caller.
pub(super) async fn cancel(shared: &Arc<Shared>) -> Result<(), AgentError> {
    let by = Instant::now() + REPLY_WAIT;
    let finished = {
        let mut state = shared.state.lock().await;
        let ready = state.takes_input();
        state.cancelling = state.in_turn || state.compacts.underway();
        if ready != state.takes_input() {
            state.report(shared).await;
        }
        state.cancelling.then(|| shared.finished.subscribe())
    };
    let cancelled = timeout_at(by, async {
        super::control(shared, json!({"subtype": "interrupt", "cancel_queued": true})).await?;
        if let Some(mut finished) = finished {
            finished.changed().await.map_err(|_| AgentError::Exited)?;
        }
        Ok(())
    })
    .await
    .unwrap_or(Err(AgentError::NoAnswer));
    if shared.run.is_gone() {
        return Err(AgentError::Exited);
    }
    let mut state = shared.state.lock().await;
    if state.cancelling {
        state.cancelling = false;
        if state.takes_input() {
            state.report(shared).await;
        }
    }
    cancelled
}

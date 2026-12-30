//! What someone asked of the chat's agent besides a prompt or Stop, held until the agent has answered. Nothing is saved
//! as done before then, so if the hub goes first, the person asks again.

use std::collections::HashMap;

use hub_scheduling::{Hold, PreparedFor, Requested, ScheduleControl, Stream};
use protocol::capability::Control;
use protocol::model::{ApprovalId, RunId, Title};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::{ControlId, ControlOutcome, ControlRequest, LaunchRequest, WorkerEvent};
use tokio::sync::oneshot;

use super::ControlError;
use super::dispatch::Dispatch;
use super::link::{Link, Lost};
use crate::store::StoreError;
use crate::store::operations::Operation;

pub(super) type Answer = Result<(), ControlError>;

/// By ID, until each has its outcome.
#[derive(Default)]
pub(super) struct Controls(HashMap<ControlId, Held>);

struct Held {
    ask: Asking,
    /// The approval it answers, so nobody else can meanwhile.
    approval: Option<ApprovalId>,
    answer: oneshot::Sender<Answer>,
    sent: bool,
}

/// What the agent is to be asked.
pub(super) struct Asking {
    /// `None` only starts the agent.
    pub(super) control: Option<Control>,
    /// What's recorded in place of `control`, if its answer has a secret.
    pub(super) without_secrets: Option<Control>,
    /// The settings to start an agent with if none is running. `None` goes only to the one that is.
    pub(super) launch: Option<ModelSelection>,
    /// Saved with the settings once the agent takes them.
    pub(super) title: Option<Title>,
    /// Its receipt is saved in the commit that records the outcome.
    pub(super) operation: Option<Operation>,
}

impl Asking {
    pub(super) fn of_its_run(control: Control) -> Self {
        Self { control: Some(control), ..Self::nothing() }
    }

    pub(super) fn nothing() -> Self {
        Self { control: None, without_secrets: None, launch: None, title: None, operation: None }
    }
}

impl Dispatch {
    pub(super) fn hold(&mut self, ask: Asking, answer: oneshot::Sender<Answer>) {
        let id = ControlId::from(uuid::Uuid::new_v4().to_string());
        self.memory.request(Requested { id: id.clone(), launch: ask.launch.clone() });
        let approval = match &ask.control {
            Some(Control::Decide { approval, .. }) => Some(approval.clone()),
            Some(_) | None => None,
        };
        self.controls.0.insert(id, Held { ask, approval, answer, sent: false });
    }

    /// Answers those that can no longer go. Only a launch waits for a worker.
    pub(super) fn settle_controls(&mut self, link: Option<&Link>) -> Result<(), StoreError> {
        if self.controls.0.is_empty() {
            return Ok(());
        }
        let facts = self.facts_on(link)?;
        let (stream, running, hold) = (facts.stream, facts.saved.run().is_some(), facts.saved.hold);
        let stopping = matches!(facts.saved.control, ScheduleControl::Stopping { .. });
        self.answer_unsent(|ask| {
            if stopping {
                return Some(Err(ControlError::Stopped));
            }
            if ask.launch.is_none() {
                let gone = stream == Stream::CaughtUp && !running;
                let not_sent = (stream == Stream::Disconnected).then_some(ControlError::NotSent);
                return not_sent.or_else(|| gone.then_some(ControlError::Gone)).map(Err);
            }
            if running && ask.control.is_none() {
                return Some(Ok(()));
            }
            hold.and_then(keeps_from_starting).map(|why| Err(ControlError::Refused(why.into())))
        });
        Ok(())
    }

    /// For a Stop.
    pub(super) fn withdraw_controls(&mut self) {
        self.answer_unsent(|_| Some(Err(ControlError::Stopped)));
    }

    /// Whether anything waited to start an agent.
    pub(super) fn cannot_start(&mut self, cause: &str) {
        self.answer_unsent(|ask| ask.launch.is_some().then(|| Err(ControlError::Refused(cause.into()))));
    }

    /// The person's to put right, as for a prompt.
    pub(super) fn unprepared(&mut self, what: PreparedFor, cause: String) {
        match what {
            PreparedFor::Prompt(prompt) => self.fail(&prompt, cause),
            PreparedFor::Control(id) => {
                self.memory.forget(&id);
                let Some(held) = self.controls.0.remove(&id) else { return };
                if held.ask.control.is_none()
                    && let Err(error) = self.store.log_failed_start(&mut self.chat, cause.clone())
                {
                    self.failed("saving why the agent didn't start", &error);
                }
                let _ = held.answer.send(Err(ControlError::Refused(cause)));
            }
        }
    }

    fn answer_unsent(&mut self, answer: impl Fn(&Asking) -> Option<Answer>) {
        let settled = self.controls.0.extract_if(|_, held| !held.sent && answer(&held.ask).is_some());
        for (id, held) in settled.collect::<Vec<_>>() {
            self.memory.forget(&id);
            if let Some(answer) = answer(&held.ask) {
                let _ = held.answer.send(answer);
            }
        }
    }

    /// What was sent on a connection that has gone isn't asked again, since the agent may have done it. The worker
    /// still reports the outcome if it has one, and the hub records that.
    pub(super) fn controls_lost(&mut self, why: &str) {
        for (id, held) in self.controls.0.extract_if(|_, held| held.sent).collect::<Vec<_>>() {
            self.memory.forget(&id);
            let _ = held.answer.send(Err(ControlError::Unconfirmed(why.into())));
        }
    }

    /// Notes that it's about to go. `None` if it can't after all, and the chat decides again.
    pub(super) fn requested(&mut self, requested: Requested) -> Result<Option<ControlRequest>, Lost> {
        let Requested { id, launch } = requested;
        // Checked first, since a launch is saved before it goes.
        if !self.controls.0.contains_key(&id) {
            self.memory.forget(&id);
            return Ok(None);
        }
        let running = self.chat.read(&self.store).map_err(|_| Lost::Storage)?.run().map(|run| run.id);
        let (run, launch) = match (running, launch) {
            (Some(run), _) => (run, None),
            (None, Some(selection)) => {
                let Some((run, launch)) = self.begin_launch(selection)? else { return Ok(None) };
                (run, Some(launch))
            }
            (None, None) => return Ok(None),
        };
        let Some(held) = self.controls.0.get_mut(&id) else { return Ok(None) };
        held.sent = true;
        let Asking { control, without_secrets, .. } = &mut held.ask;
        let without_secrets = without_secrets.take().map(Box::new);
        Ok(Some(ControlRequest { id, run, launch, control: control.take().map(Box::new), without_secrets }))
    }

    fn begin_launch(&mut self, selection: ModelSelection) -> Result<Option<(RunId, LaunchRequest)>, Lost> {
        let opening = self.opening()?;
        let login = self.take_login();
        let run = self.store.start_run(&mut self.chat, selection.agent, login.as_ref());
        let Some(run) = run.map_err(|error| self.unsaved("saving that the agent is about to start", &error))? else {
            self.memory.unprepared();
            return Ok(None);
        };
        let opening = opening(run);
        self.launches(&opening, login);
        Ok(Some((run, LaunchRequest { selection, opening })))
    }

    /// The caller's operation, which gets its receipt in the commit that records `event`, and the title to save then.
    pub(super) fn completes(&self, event: &WorkerEvent) -> (Option<Operation>, Option<Title>) {
        let WorkerEvent::ControlCompleted { id, outcome: ControlOutcome::Done, .. } = event else {
            return (None, None);
        };
        self.controls.0.get(id).map_or((None, None), |held| (held.ask.operation, held.ask.title.clone()))
    }

    pub(super) fn control_answered(&mut self, event: &WorkerEvent) {
        let WorkerEvent::ControlCompleted { id, outcome, .. } = event else { return };
        let Some(held) = self.controls.0.remove(id) else { return };
        let _ = held.answer.send(match outcome {
            ControlOutcome::Done => Ok(()),
            ControlOutcome::Gone => Err(ControlError::Gone),
            ControlOutcome::AfterTheTurn => Err(ControlError::AfterTheTurn),
            ControlOutcome::Refused(why) => Err(ControlError::Refused(why.clone())),
            ControlOutcome::Unconfirmed(why) => Err(ControlError::Unconfirmed(why.clone())),
        });
    }
}

impl Controls {
    pub(super) fn answers(&self, id: &ApprovalId) -> bool {
        self.0.values().any(|held| held.approval.as_ref() == Some(id))
    }
}

/// `None` for a setup that's still running, which it waits for as a prompt does.
fn keeps_from_starting(hold: Hold) -> Option<&'static str> {
    match hold {
        Hold::SetupRunning => None,
        Hold::ChatClosed => Some("this chat is closed"),
        Hold::WorkspaceUnavailable | Hold::EndingForArchive => Some("this workspace isn't open"),
        Hold::Unknown => Some("the chat can't start an agent now"),
    }
}

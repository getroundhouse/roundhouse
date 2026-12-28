use protocol::capability::Control;
use protocol::model::{ClientMessageId, RunId};
use protocol::prompt::ModelSelection;
use protocol::worker::sessions::{ControlId, ControlOutcome, SentCommand, StopRequest, WorkerEvent};
use rrpc::SourceId;

use super::asking::Requested;
use super::prompts::PromptRecord;

/// What only the hub's memory has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InMemory {
    pub(crate) in_flight: Option<ClientMessageId>,
    /// In the order they were asked for, each until its outcome.
    pub(crate) requested: Vec<Requested>,
    /// The control with no outcome yet. It can be one from before the hub restarted.
    pub(crate) asking: Option<ControlId>,
    /// What each run didn't take, which nothing asks it again by itself.
    turned_down: Vec<(RunId, Box<Control>)>,
    /// With no outcome yet, on this connection or on one before that the worker says it has it from.
    pub(crate) stop_sent: bool,
    /// Ends the chat's run so another can take its place. Whoever asked is waiting, so it's kept nowhere else.
    pub(crate) letting_go: Option<StopRequest>,
    /// The stream in which the worker has said, on this connection, what it still has from those before. Anything else
    /// the hub sent on them has its outcome recorded or never arrived.
    reconciled: Option<SourceId>,
    /// What the worker has the files and launch inputs for, with the selection they're for.
    prepared: Option<(PreparedFor, ModelSelection)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreparedFor {
    Prompt(ClientMessageId),
    Control(ControlId),
}

impl InMemory {
    /// Replaces what was prepared before, as it does on the worker.
    pub fn prepared(&mut self, what: PreparedFor, selection: ModelSelection) {
        self.prepared = Some((what, selection));
    }

    /// Something the preparation went by has changed.
    pub fn unprepared(&mut self) {
        self.prepared = None;
    }

    pub(crate) fn is_prepared(&self, prompt: &PromptRecord) -> bool {
        let selection = prompt.prompt.selection.as_deref();
        let is_for = |what: &PreparedFor| matches!(what, PreparedFor::Prompt(id) if *id == prompt.id);
        self.prepared.as_ref().is_some_and(|(what, of)| is_for(what) && Some(of) == selection)
    }

    pub(crate) fn is_prepared_to_ask(&self, control: &ControlId, selection: &ModelSelection) -> bool {
        let is_for = |what: &PreparedFor| matches!(what, PreparedFor::Control(id) if id == control);
        self.prepared.as_ref().is_some_and(|(what, of)| is_for(what) && of == selection)
    }

    pub(crate) fn turned_down(&self, run: RunId, control: &Control) -> bool {
        self.turned_down.iter().any(|(by, what)| *by == run && **what == *control)
    }

    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    pub fn sending(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Called after the command is registered and before its result can be recorded.
    pub fn sent(&mut self, command: &SentCommand) {
        match command {
            SentCommand::Deliver(prompt) => {
                self.in_flight = Some(prompt.clone());
                // Another attempt can come much later, when the login has expired.
                self.prepared = None;
            }
            SentCommand::Control(control) => {
                self.asking = Some(control.clone());
                self.prepared = None;
            }
            SentCommand::Stop => self.stop_sent = true,
        }
    }

    pub fn awaits(&self, command: &SentCommand) -> bool {
        match command {
            SentCommand::Deliver(prompt) => self.in_flight.as_ref() == Some(prompt),
            SentCommand::Control(control) => self.asking.as_ref() == Some(control),
            SentCommand::Stop => self.stop_sent,
        }
    }

    pub fn disconnected(&mut self) {
        self.stop_sent = false;
        self.reconciled = None;
        self.in_flight = None;
        // It goes again unless the worker says it has it.
        self.asking = None;
        // The next connection can be to another worker.
        self.prepared = None;
    }

    /// Whatever the worker had taken is over, even a prompt it never gave an outcome for.
    pub fn stopped(&mut self) {
        self.in_flight = None;
        self.asking = None;
        self.stop_sent = false;
    }

    /// The caller also checks that its current watch has caught up.
    pub fn reconciled_with(&self, source: SourceId) -> bool {
        self.reconciled == Some(source)
    }

    pub fn learned(&mut self, source: SourceId, event: &WorkerEvent) {
        if let WorkerEvent::Outstanding { stop, control, .. } = event {
            self.reconciled = Some(source);
            self.asking.clone_from(control);
            self.stop_sent |= stop;
        }
        if let WorkerEvent::ControlCompleted { run, control: Some(control), outcome, .. } = event {
            self.turned_down.retain(|(by, _)| by == run);
            if *outcome != ControlOutcome::Done {
                self.turned_down.push((*run, control.clone()));
            }
        }
        match event.answers() {
            Some(SentCommand::Deliver(prompt)) => {
                self.in_flight.take_if(|sent| sent == prompt);
            }
            Some(SentCommand::Control(control)) => {
                self.asking.take_if(|asking| *asking == control);
                self.forget(&control);
            }
            Some(SentCommand::Stop) => self.stop_sent = false,
            None => {}
        }
    }
}

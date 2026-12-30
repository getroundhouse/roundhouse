//! One sequence per run. A native conversation or CLI change has no bearing on its numbers.

use agent_interface::{Activity, ExecutionReport, HandoffOutcome};
use protocol::model::ClientMessageId;
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Foreground;
use tokio::sync::watch;

enum Phase {
    Starting,
    Between,
    During(Activity),
}

pub(super) struct Turns {
    number: u64,
    phase: Phase,
    admitted: watch::Sender<Option<u64>>,
    takes_input: bool,
    pub(super) selection: ModelSelection,
}

impl Turns {
    pub(super) fn new(selection: ModelSelection) -> Self {
        Self { number: 0, phase: Phase::Starting, admitted: watch::Sender::default(), takes_input: false, selection }
    }

    pub(super) fn observe(&self) -> watch::Receiver<Option<u64>> {
        self.admitted.subscribe()
    }

    pub(super) fn active(&self) -> bool {
        matches!(self.phase, Phase::During(_))
    }

    pub(super) fn current(&self) -> Option<u64> {
        self.active().then_some(self.number)
    }

    // A CLI can say it is ready as it opens, before handling the command we launched it for.
    pub(super) fn takes_input(&self) -> bool {
        self.takes_input && !matches!(self.phase, Phase::Starting)
    }

    pub(super) fn foreground(&self) -> Foreground {
        let turn = self.number;
        match self.phase {
            Phase::Starting => Foreground::Starting,
            Phase::Between => Foreground::Idle,
            Phase::During(Activity::Working) => Foreground::Running { turn },
            Phase::During(Activity::WaitingApproval) => Foreground::WaitingApproval { turn },
        }
    }

    pub(super) fn report(&mut self, report: ExecutionReport) -> Option<(ClientMessageId, HandoffOutcome)> {
        match report {
            ExecutionReport::Begin { activity, takes_input, selection } => {
                if self.active() {
                    return None;
                }
                self.number += 1;
                self.phase = Phase::During(activity);
                self.selection = selection;
                self.takes_input = takes_input;
                self.admitted.send_replace(Some(self.number));
            }
            ExecutionReport::During { activity, takes_input, selection } => {
                if self.active() {
                    self.selection = selection;
                    self.phase = Phase::During(activity);
                    self.takes_input = takes_input;
                }
            }
            ExecutionReport::Between { takes_input, selection } => {
                if !self.active() {
                    self.selection = selection;
                    self.takes_input = takes_input;
                }
            }
            ExecutionReport::Handoff { prompt, outcome } => return Some((prompt, outcome)),
        }
        None
    }

    /// A launch can finish with a refused command and no readiness report.
    pub(super) fn opened(&mut self) {
        if matches!(self.phase, Phase::Starting) {
            self.phase = Phase::Between;
        }
    }

    pub(super) fn revoke(&mut self) {
        self.admitted.send_replace(None);
        self.takes_input = false;
    }

    /// A result can be the first evidence of a turn. It still consumes a number.
    pub(super) fn finish(&mut self) -> u64 {
        self.revoke();
        if !self.active() {
            self.number += 1;
        }
        self.phase = Phase::Between;
        self.number
    }
}

impl Drop for Turns {
    fn drop(&mut self) {
        self.revoke();
    }
}

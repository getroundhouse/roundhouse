//! Ending a chat's run so that another can take its place, as restarting the agent and moving the chat to another
//! account do.

use protocol::client::chat_controls::Waiting;
use protocol::event::TaskKind;
use protocol::model::RunId;
use protocol::worker::executions::{EndRunOutcome, Execution, Foreground, StopRequest};

use super::control::ScheduleControl;
use super::decision::{Facts, Next, SavedSchedule, Stream};
use super::memory::InMemory;

/// Why the run is still the chat's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Ending it would cut something short, and nobody said to do that anyway.
    AtWork {
        turn: bool,
        background: u32,
    },
    /// A stop is under way, which says itself how it went.
    Stopping,
    Unreachable,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LettingGo {
    pub request: StopRequest,
    /// Whether the agent is idle until something it waits for, so another run has to be there to hear of it.
    pub waiting: bool,
}

impl Kept {
    pub fn interrupting(execution: &Execution) -> Self {
        let tasks = execution.tasks.iter().filter(|task| task.kind != TaskKind::Wait).count();
        Self::AtWork { turn: execution.turn().is_some(), background: u32::try_from(tasks).unwrap_or(u32::MAX) }
    }
}

impl Facts<'_> {
    /// `None` if `run` isn't the chat's.
    pub fn let_go(self, run: RunId, force: bool) -> Result<Option<LettingGo>, Kept> {
        let Some(execution) = self.saved.runs(run) else { return Ok(None) };
        if matches!(self.saved.control, ScheduleControl::Stopping { .. }) {
            return Err(Kept::Stopping);
        }
        if self.stream != Stream::CaughtUp {
            return Err(Kept::Unreachable);
        }
        let idle = matches!(execution.foreground, Foreground::Idle | Foreground::Terminating { .. });
        let only_waits = execution.tasks.iter().all(|task| task.kind == TaskKind::Wait);
        let at_work = !idle || !only_waits || self.saved.handoff.is_some();
        if at_work && !force {
            return Err(Kept::interrupting(execution));
        }
        // The worker takes a wait or a goal for work, and neither goes with the run.
        let nothing_left = execution.idle_for_switch() && !self.saved.has_unfinished_goal();
        let request = if nothing_left && !force { StopRequest::IfIdle(run) } else { StopRequest::End(run) };
        Ok(Some(LettingGo { request, waiting: !at_work && !execution.tasks.is_empty() }))
    }
}

impl<'a, P: crate::Scheduled> Facts<'a, P> {
    /// Prompts wait, so none reaches the run that's going.
    pub(crate) fn letting_go(self) -> Option<Next<'a, &'a P>> {
        let request = self.memory.letting_go?;
        Some(match self.behind_the_stream() {
            Some(waiting) => Next::Wait(waiting),
            None if self.memory.stop_sent => Next::Wait(Waiting::AgentEnding),
            None => Next::Stop(request),
        })
    }
}

impl SavedSchedule {
    pub fn runs(&self, run: RunId) -> Option<&Execution> {
        self.execution.as_ref().filter(|execution| execution.run.as_ref().is_some_and(|current| current.id == run))
    }
}

impl InMemory {
    /// Until [`Self::keep`]. One that has to end the run whatever it's doing isn't weakened by one that doesn't.
    pub fn let_go(&mut self, request: StopRequest) {
        if !matches!(self.letting_go, Some(StopRequest::End(_))) {
            self.letting_go = Some(request);
        }
    }

    pub fn keep(&mut self) {
        self.letting_go = None;
    }

    /// A reply to an earlier idle check cannot end a stronger request for the same run.
    pub fn answers(&self, run: RunId, outcome: &EndRunOutcome) -> bool {
        match self.letting_go {
            Some(StopRequest::End(asked)) => asked == run && !matches!(outcome, EndRunOutcome::Busy),
            Some(StopRequest::IfIdle(asked)) => asked == run,
            Some(StopRequest::Work) | None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::turns::GoalStatus;
    use protocol::event::AgentTask;
    use protocol::model::StoppedBy;

    use super::*;
    use crate::Agents;
    use crate::testing::{claude, idle, run, running};

    const RUN: RunId = RunId::new(1);

    fn chat(execution: Execution) -> SavedSchedule {
        crate::deciding::chat(run().selection.agent, execution)
    }

    fn asked(saved: &SavedSchedule, stream: Stream, force: bool) -> Result<Option<LettingGo>, Kept> {
        let (memory, agents) = (InMemory::default(), Agents::new([claude()].into()));
        Facts { saved, memory: &memory, agents: &agents, stream }.let_go(RUN, force)
    }

    fn with(kind: TaskKind) -> Execution {
        Execution { tasks: vec![AgentTask::new("t", kind)], ..idle() }
    }

    #[test]
    fn a_run_goes_at_once_unless_that_cuts_something_short() {
        let goes = |request, waiting| Ok(Some(LettingGo { request, waiting }));
        let ask = |saved: &SavedSchedule, force| asked(saved, Stream::CaughtUp, force);
        assert_eq!(ask(&chat(idle()), false), goes(StopRequest::IfIdle(RUN), false));
        assert_eq!(ask(&chat(with(TaskKind::Wait)), false), goes(StopRequest::End(RUN), true));
        let paused = SavedSchedule { goal: Some(GoalStatus::Paused), ..chat(idle()) };
        assert_eq!(ask(&paused, false), goes(StopRequest::End(RUN), false));

        assert_eq!(ask(&chat(with(TaskKind::Command)), false), Err(Kept::AtWork { turn: false, background: 1 }));
        assert_eq!(ask(&chat(running()), false), Err(Kept::AtWork { turn: true, background: 0 }));
        let handed = SavedSchedule { handoff: Some("a".into()), ..chat(idle()) };
        for at_work in [chat(running()), chat(with(TaskKind::Command)), handed] {
            assert!(matches!(ask(&at_work, false), Err(Kept::AtWork { .. })));
            assert_eq!(ask(&at_work, true), goes(StopRequest::End(RUN), false));
        }
    }

    #[test]
    fn a_run_thats_gone_needs_nothing_and_one_the_hub_cant_stop_stays() {
        assert_eq!(asked(&chat(Execution::without_an_agent()), Stream::Disconnected, true), Ok(None));
        assert_eq!(asked(&chat(idle()), Stream::Disconnected, true), Err(Kept::Unreachable));
        let stopping = SavedSchedule {
            control: ScheduleControl::Stopping { failed: None, by: StoppedBy::Person },
            ..chat(idle())
        };
        assert_eq!(asked(&stopping, Stream::CaughtUp, true), Err(Kept::Stopping));
    }

    #[test]
    fn being_told_the_run_is_busy_ends_only_a_request_that_minds() {
        let mut memory = InMemory::default();
        memory.let_go(StopRequest::IfIdle(RUN));
        assert!(memory.answers(RUN, &EndRunOutcome::Busy));
        memory.let_go(StopRequest::End(RUN));
        memory.let_go(StopRequest::IfIdle(RUN));
        assert!(!memory.answers(RUN, &EndRunOutcome::Busy));
        assert!(!memory.answers(RunId::new(2), &EndRunOutcome::Gone));
        assert!(memory.answers(RUN, &EndRunOutcome::Gone));
    }
}

//! The two questions the hub asks of live work have different answers for approvals and waits.
use protocol::event::TaskKind;
use protocol::worker::executions::{Foreground, TurnId};

use crate::{SavedSchedule, ScheduleControl, Stream};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub fresh: bool,
    pub running: bool,
    pub keeps_awake: bool,
}

impl SavedSchedule {
    pub fn work(&self, stream: Stream) -> Work {
        let Some(execution) = self.execution.as_ref().filter(|_| stream == Stream::CaughtUp) else {
            return Work::default();
        };
        let stopping = matches!(self.control, ScheduleControl::Stopping { failed: None, .. });
        let failed_stop = matches!(self.control, ScheduleControl::Stopping { failed: Some(_), .. });
        let working = stopping
            || matches!(
                execution.foreground,
                Foreground::Starting | Foreground::Running { .. } | Foreground::Terminating { .. }
            );
        let asking = matches!(execution.foreground, Foreground::WaitingApproval { .. });
        let background = execution.tasks.iter().any(|task| task.kind != TaskKind::Wait);
        Work {
            fresh: true,
            running: !failed_stop && (working || asking || background),
            keeps_awake: stopping || (working && !self.awaits_approval()) || !execution.tasks.is_empty(),
        }
    }

    /// Failure holds the queue. Work already sent can still need the person's approval.
    fn permits_requests(&self) -> bool {
        matches!(self.control, ScheduleControl::Active | ScheduleControl::Failed { .. })
            && self
                .execution
                .as_ref()
                .is_some_and(|execution| !matches!(execution.foreground, Foreground::Terminating { .. }))
    }

    pub fn admits(&self, turn: TurnId) -> bool {
        self.permits_requests() && self.turn() == Some(turn)
    }

    /// A bound call may overtake the worker stream. Wait only while its exact number can still arrive.
    pub fn awaiting_turn(&self, turn: TurnId) -> bool {
        self.permits_requests()
            && self.run().is_some_and(|run| run.id == turn.run)
            && self.finished_through.is_none_or(|number| number < turn.number)
            && self.turn().is_none_or(|open| open.number < turn.number)
    }

    /// A result may be the first evidence of work. A different open turn is never its target.
    pub fn accepts_result(&self, turn: TurnId) -> bool {
        self.run().is_some_and(|run| run.id == turn.run)
            && self.turn().is_none_or(|open| open == turn)
            && self.finished_through.is_none_or(|number| number < turn.number)
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::{AgentTask, TaskKind};
    use protocol::model::{AgentKind, RunId, StoppedBy};
    use protocol::worker::executions::{Foreground, TurnId};

    use super::*;
    use crate::deciding::chat;
    use crate::testing::{idle, running, starting};

    #[test]
    fn replay_does_not_count_as_live_work() {
        let saved = chat(AgentKind::Claude, running());
        for stream in [Stream::Disconnected, Stream::CatchingUp] {
            assert_eq!(saved.work(stream), Work::default());
        }
        let both = Work { fresh: true, running: true, keeps_awake: true };
        assert_eq!(saved.work(Stream::CaughtUp), both);
        assert_eq!(chat(AgentKind::Claude, starting()).work(Stream::CaughtUp), both);
    }

    #[test]
    fn restart_and_sleep_treat_waits_and_approvals_differently() {
        for (foreground, task, running, keeps_awake) in [
            (Foreground::Idle, None, false, false),
            (Foreground::Idle, Some(TaskKind::Wait), false, true),
            (Foreground::Idle, Some(TaskKind::Command), true, true),
            (Foreground::WaitingApproval { turn: 1 }, None, true, false),
            (Foreground::Terminating { turn: Some(1) }, None, true, true),
        ] {
            let mut execution = idle();
            execution.foreground = foreground;
            execution.tasks = task.into_iter().map(|kind| AgentTask::new("task", kind)).collect();
            let saved = chat(AgentKind::Claude, execution);
            assert_eq!(saved.work(Stream::CaughtUp), Work { fresh: true, running, keeps_awake });
        }
    }

    #[test]
    fn an_early_call_can_wait_for_only_its_own_turn() {
        let mut saved = chat(AgentKind::Claude, idle());
        let turn = TurnId { run: RunId::new(1), number: 1 };
        assert!(saved.awaiting_turn(turn));
        assert!(!saved.admits(turn));
        saved.execution = Some(running());
        assert!(!saved.awaiting_turn(turn));
        assert!(saved.admits(turn));
        saved.execution = Some(idle());
        saved.finished_through = Some(1);
        assert!(!saved.awaiting_turn(turn));
        assert!(!saved.admits(turn));
        assert!(!saved.accepts_result(turn));
        let next = TurnId { number: 2, ..turn };
        assert!(saved.awaiting_turn(next));
        assert!(saved.accepts_result(next));
    }

    #[test]
    fn a_held_queue_does_not_revoke_the_next_pending_prompts_authority() {
        let mut saved = chat(AgentKind::Claude, idle());
        saved.control = ScheduleControl::Failed { why: crate::Failure::Interrupted };
        let turn = TurnId { run: RunId::new(1), number: 2 };
        assert!(saved.awaiting_turn(turn));
        saved.execution.as_mut().unwrap().foreground = Foreground::Running { turn: 2 };
        assert!(saved.admits(turn));
        saved.undecided.push(protocol::model::ApprovalId::for_settings_change("a"));
        let waiting = Work { fresh: true, running: true, keeps_awake: false };
        assert_eq!(saved.work(Stream::CaughtUp), waiting);
        saved.execution.as_mut().unwrap().tasks.push(AgentTask::new("task", TaskKind::Command));
        assert!(saved.work(Stream::CaughtUp).keeps_awake);
        saved.execution.as_mut().unwrap().foreground = Foreground::Terminating { turn: Some(2) };
        assert!(!saved.admits(turn));
        assert!(!saved.awaiting_turn(TurnId { number: 3, ..turn }));
    }

    #[test]
    fn a_stop_refuses_tools_but_can_still_hear_the_result() {
        let mut saved = chat(AgentKind::Claude, running());
        let turn = saved.turn().unwrap();
        assert!(saved.admits(turn));
        for other in [TurnId { number: 2, ..turn }, TurnId { run: RunId::new(2), ..turn }] {
            assert!(!saved.admits(other));
            assert!(!saved.accepts_result(other));
        }
        for failed in [None, Some("still running".to_owned())] {
            let running = failed.is_none();
            saved.control = ScheduleControl::Stopping { failed, by: StoppedBy::Person };
            assert!(!saved.admits(turn));
            assert!(saved.accepts_result(turn));
            assert_eq!(saved.work(Stream::CaughtUp).running, running);
        }
        saved.execution.as_mut().unwrap().finish_turn();
        assert!(!saved.admits(turn));
        assert!(saved.turn().is_none());
    }
}

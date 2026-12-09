use std::time::Duration;

use tokio::time::Instant;

use super::super::Hold;

#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Delays {
    pub(in super::super) linger: Duration,
    pub(in super::super) retry: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Step {
    Start,
    Stop,
    Nothing,
}

#[derive(Debug, Default)]
pub(in super::super) struct Timing {
    pub(super) let_go_at: Option<Instant>,
    pub(super) start_again_at: Option<Instant>,
}

impl Timing {
    pub(in super::super) fn step(&mut self, wanted: Hold, running: bool, now: Instant, delays: Delays) -> Step {
        match wanted {
            Hold::Keep => {
                self.let_go_at = None;
                if running || self.start_again_at.is_some_and(|at| now < at) {
                    return Step::Nothing;
                }
                self.start_again_at = None;
                Step::Start
            }
            Hold::LetGoSoon if running => {
                let at = *self.let_go_at.get_or_insert(now + delays.linger);
                if now < at {
                    return Step::Nothing;
                }
                self.let_go_at = None;
                Step::Stop
            }
            Hold::LetGoSoon => {
                *self = Self::default();
                Step::Nothing
            }
            Hold::LetGoNow => {
                *self = Self::default();
                if running { Step::Stop } else { Step::Nothing }
            }
        }
    }

    /// Has the program start again after `delays.retry`, not straight away, so a program that can't run costs a start
    /// every so often, not one after another.
    pub(in super::super) fn failed(&mut self, now: Instant, delays: Delays) {
        self.start_again_at = Some(now + delays.retry);
    }

    /// `None` if only a change brings the next step.
    pub(in super::super) fn next_step_at(&self) -> Option<Instant> {
        match (self.let_go_at, self.start_again_at) {
            (Some(let_go), Some(start_again)) => Some(let_go.min(start_again)),
            (at, None) | (None, at) => at,
        }
    }
}

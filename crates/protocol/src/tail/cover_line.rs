use serde::{Deserialize, Serialize};

use super::stream::{Tail, later};
use crate::capability::output::{CoverLine, CoverWait};
use crate::model::RunId;

/// Only its adapter closing its wait, or the agent exiting, ends it, since only the adapter knows whether the agent has
/// answered. A device tells one line from the next by its run, wait and number.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Covering {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    #[n(2)]
    pub line: CoverLine,
}

impl Tail {
    pub fn covering(&mut self, run: RunId, line: CoverLine) {
        self.covering = Some(Box::new(Covering { run: Some(run), line }));
    }

    pub fn covered(&mut self, run: RunId, wait: CoverWait) {
        self.covering = self.covering.take().filter(|covering| covering.run != Some(run) || covering.line.wait != wait);
    }

    pub(super) fn uncovered(&mut self, run: Option<RunId>) {
        self.covering = self.covering.take().filter(|covering| later(run, covering.run));
    }

    pub fn uncover(&mut self) -> bool {
        self.covering.take().is_some()
    }
}

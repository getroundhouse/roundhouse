//! Every subscriber's tail has it while conversation mode is on, as [`protocol::tail::Covering`] says.

use protocol::capability::output::{CoverLine, CoverWait};
use protocol::model::RunId;

use super::{LiveItem, LiveSession, LiveState, publish};

impl LiveSession {
    /// Puts the run's cover line in the tail while the run is the session's and conversation mode is on, since
    /// otherwise nobody is listening for it.
    pub(super) fn covering(&self, run: RunId, line: CoverLine) {
        let mut state = self.state.lock();
        if !is_listened_for(&state, run) {
            return;
        }
        state.tail.covering(run, line);
        publish(&mut state, LiveItem::Rewritten);
    }

    /// Ends the run's cover line if the line is for that wait.
    pub(super) fn covered(&self, run: RunId, wait: CoverWait) {
        let mut state = self.state.lock();
        let before = state.tail.covering.is_some();
        state.tail.covered(run, wait);
        if before && state.tail.covering.is_none() {
            publish(&mut state, LiveItem::Rewritten);
        }
    }
}

fn is_listened_for(state: &LiveState, run: RunId) -> bool {
    state.agent.is_some_and(|agent| agent.run == run) && !state.interaction.is_typing()
}

/// Conversation mode is off, so nobody is listening for it. Tells every subscriber if there was one.
pub(super) fn nobody_listening(state: &mut LiveState) {
    if state.tail.uncover() {
        publish(state, LiveItem::Rewritten);
    }
}

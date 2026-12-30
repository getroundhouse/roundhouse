//! What a conformance trial captures the CLI's stdio with. It's in the adapter, since a program between it and the CLI
//! would change the process the trial is about. Only a `testing` build can make one, since what people write is in it.

#[cfg(not(any(test, feature = "testing")))]
use protocol::model::AgentConversationId;
#[cfg(not(any(test, feature = "testing")))]
use serde_json::Value;

#[cfg(any(test, feature = "testing"))]
pub(crate) use crate::conformance::capture::Tap;

/// Without `testing` a process's `Option<Tap>` is always `None`, and the calls that would tell it something compile to
/// nothing.
#[cfg(not(any(test, feature = "testing")))]
#[derive(Clone)]
pub(crate) enum Tap {}

#[cfg(not(any(test, feature = "testing")))]
impl Tap {
    pub(crate) fn launched(&self, _resume: bool, _session: Option<&AgentConversationId>, _args: &[String]) {
        match *self {}
    }

    pub(crate) fn wrote(&self, _line: &Value) {
        match *self {}
    }

    pub(crate) fn read(&self, _line: &str) {
        match *self {}
    }

    pub(crate) fn exited(&self, _code: Option<i32>, _signal: Option<i32>, _requested: bool) {
        match *self {}
    }
}

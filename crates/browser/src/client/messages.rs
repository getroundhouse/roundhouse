use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A session the browser attached to a target with `flatten`, whose commands and events carry its ID.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

/// Something the browser says unasked, such as `Target.attachedToTarget`, in the session it's from. An event of the
/// browser itself, rather than of a page, has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session: Option<SessionId>,
}

/// Why the browser refused a command, as it said.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Refusal {
    pub(super) code: i64,
    pub(super) message: String,
}

/// A reply has an `id`, and an event a `method` and none.
#[derive(Deserialize)]
pub(super) struct Incoming {
    pub(super) id: Option<u64>,
    pub(super) result: Option<Value>,
    pub(super) error: Option<Refusal>,
    pub(super) method: Option<String>,
    #[serde(default)]
    pub(super) params: Value,
    #[serde(rename = "sessionId")]
    pub(super) session: Option<SessionId>,
}

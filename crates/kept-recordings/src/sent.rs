//! What was sent from a field that had been dictated into, so what its recordings came out as can be set against what
//! the person made of it.

use serde::{Deserialize, Serialize};

use crate::Field;

/// One JSON line for each thing sent, in order.
pub const SENT: &str = "sent.jsonl";

/// A JSON list of [`SentFrom`] where a recording has been kept and nothing sent since. Absent while nothing waits.
pub const UNSENT: &str = "unsent.json";

/// The form this build writes [`Sent`] in. A later build reads an earlier one's.
pub const SENT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub version: u32,
    /// Since the Unix epoch.
    pub sent_at_ms: u64,
    pub from: SentFrom,
    /// As it was first sent, though the hub may have refused it.
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SentFrom {
    pub field: Field,
    /// `None` when it's for one not made yet.
    pub workspace: Option<String>,
    pub chat: Option<String>,
    pub said_out_loud: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Sent, SentFrom};

    #[test]
    fn version_1_is_read() {
        let from = json!({"field": "composer", "workspace": "w1", "chat": "s1", "said_out_loud": false});
        let written = json!({"version": 1, "sent_at_ms": 1_795_600_000_000_u64, "from": from, "text": "Fix it."});
        let sent: Sent = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(serde_json::to_value(&sent).unwrap(), written);
        assert_eq!(serde_json::from_value::<SentFrom>(from).unwrap(), sent.from, "as what's unsent is written too");
    }
}

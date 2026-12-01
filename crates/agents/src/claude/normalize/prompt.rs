use serde_json::Value;

use super::{Parsed, other, str_of};

/// The CLI says `queued` when it reads a prompt, `started` when it takes it in, and `completed` or `cancelled` when
/// that turn ends. A prompt `cancelled` before it `started` was dropped unread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptProgress {
    Started,
    Cancelled,
    Other,
}

pub(super) fn command_lifecycle(value: &Value) -> Parsed {
    let Some(uuid) = str_of(value, "command_uuid") else { return other("command_lifecycle") };
    let progress = match str_of(value, "state") {
        Some("started") => PromptProgress::Started,
        Some("cancelled") => PromptProgress::Cancelled,
        // The prompt's being taken and the turn's end say these.
        Some("queued" | "completed") => return Parsed::Drop,
        _ => PromptProgress::Other,
    };
    Parsed::Prompt { uuid: uuid.to_string(), progress }
}

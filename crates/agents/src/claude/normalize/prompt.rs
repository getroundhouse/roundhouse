use serde_json::Value;

use super::{Parsed, other, str_of};

/// The CLI says `queued` when it reads a prompt, `started` when it takes it in, and `completed` or `cancelled` when
/// that turn ends. A prompt that ends before it `started` was dropped unread, unless it `completed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptProgress {
    Queued,
    Started,
    Completed,
    Cancelled,
    /// The CLI is exiting with it still queued.
    Discarded,
    /// It was never queued, and never will be.
    Refused,
    Other,
}

pub(super) fn command_lifecycle(value: &Value) -> Parsed {
    let Some(uuid) = str_of(value, "command_uuid") else { return other("command_lifecycle") };
    let progress = match str_of(value, "state") {
        Some("queued") => PromptProgress::Queued,
        Some("started") => PromptProgress::Started,
        Some("completed") => PromptProgress::Completed,
        Some("cancelled") => PromptProgress::Cancelled,
        Some("discarded") => PromptProgress::Discarded,
        Some("refused") => PromptProgress::Refused,
        _ => PromptProgress::Other,
    };
    Parsed::Prompt { uuid: uuid.to_string(), progress }
}

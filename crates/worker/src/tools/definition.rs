//! A tool of the browser's or the computer's, defined with hints that say what it does by one rule for both.

use serde_json::{Value, json};

/// What a tool does, which its hints say by one rule for every tool. Whether a CLI asks before a call follows from them
/// and is the owner's to decide, so no hint is chosen to have a CLI ask or not.
#[derive(Clone, Copy)]
pub(super) enum Does {
    /// It changes nothing a page, a site, an app or another chat sees, as a screenshot doesn't.
    Reads,
    /// It changes what this chat is shown, or which tab it acts on, and asked again with the same input it does
    /// nothing more, as opening an address does. Loading a page is what any visit does, so it isn't destructive.
    Moves,
    /// As [`Does::Moves`], but asked again it does more, as going back again or scrolling again goes further.
    MovesFurther,
    /// It does what a page or an app lets a person do, or runs the agent's own code in a page, any of which a site or
    /// an app may act on, such as by taking an order or saving a file, so it's destructive, and asked again it does it
    /// again.
    Acts,
}

impl Does {
    /// Every tool is open-world, since each reads or acts on pages of the web or apps on a computer, which the hub
    /// doesn't control.
    /// `destructiveHint` and `idempotentHint` mean something only for a tool that isn't read-only, so a read-only tool
    /// has neither.
    fn hints(self) -> Value {
        let (destructive, idempotent) = match self {
            Self::Reads => return json!({ "readOnlyHint": true, "openWorldHint": true }),
            Self::Moves => (false, true),
            Self::MovesFurther => (false, false),
            Self::Acts => (true, false),
        };
        json!({
            "readOnlyHint": false,
            "destructiveHint": destructive,
            "idempotentHint": idempotent,
            "openWorldHint": true,
        })
    }
}

/// A tool, whose input has `properties`, of which those named in `required` have to be given.
pub(super) fn definition(
    name: &str,
    title: &str,
    description: &str,
    properties: &Value,
    required: &[&str],
    does: Does,
) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties, "additionalProperties": false });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    json!({ "name": name, "title": title, "description": description, "inputSchema": schema, "annotations": does.hints() })
}

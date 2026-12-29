use diagnostics::{Category, Fact};
use serde_json::{Value, json};

use super::super::diagnostics::{Section, Window};
use super::fields::{chat_input, definition, described, workspace_input};
use crate::hub::tools::mcp::schema::{choices, link, nonempty, object, positive, timestamp};

pub(in crate::hub::tools::mcp::reads) fn diagnostics() -> Value {
    let sections = Section::ALL.iter().map(|s| s.key()).collect::<Vec<_>>();
    let mut input = object(
        &[],
        json!({
            "chat":chat_input(),
            "workspace":described(workspace_input(),"Instead of chat. Includes hub, worker, workspace and resources only."),
            "sections":nonempty(choices(&sections)),
            "detail":choices(&["summary","full"]),
            "cursor":described(json!({"type":"object"}),"Repeat the same arguments with this cursor for more servers.")
        }),
    );
    input["not"] = json!({"required":["chat","workspace"]});
    let mut fields = json!({"chat":link("chat"), "workspace_link":link("workspace"), "read_at":timestamp(),
        "through_seq":sequence(),"cursor":{"type":"object"}});
    for section in sections {
        fields[section] = json!({"type":"object","required":["state"]});
    }
    definition(
        "get_diagnostics",
        "Get diagnostics",
        "Inspect hub records for a chat or workspace, including the last failure, title checks, login expiry, prompt delivery and \
         worker connection. The hub, worker and run sections each show the latest process memory, CPU and freshness \
         when available. In cpu_percent, 100% means one core. Never contacts a worker. Use get_transcript view \
         diagnostics for events or timeline to include messages.",
        input,
        object(&["workspace_link", "read_at"], fields),
    )
}

fn sequence() -> Value {
    json!({"type":"integer","minimum":0})
}

pub(super) fn add_filters(input: &mut Value) {
    let fields = &mut input["properties"];
    fields["categories"] = nonempty(choices(Category::KEYS));
    fields["kinds"] = nonempty(choices(Fact::KINDS));
    fields["run"] = json!({"type":"string","pattern":"^r[1-9][0-9]*$"});
    fields["since"] =
        described(json!({"type":"string","format":"date-time"}), "Events recorded at or after this instant.");
    fields["until"] = described(json!({"type":"string","format":"date-time"}), "Events recorded before this instant.");
    fields["around"] = described(positive(), "Center on this event. Choose only one of before, after and around.");
    fields["after"] = described(positive(), "Read events after this event.");
    fields["through_seq"] = described(sequence(), "Repeat this and the filters for stable event pages.");
    fields["limit"] = json!({"type":"integer","minimum":1,"maximum":Window::MAX,"default":Window::DEFAULT});
    fields["block_cursor"] =
        described(json!({"type":"object"}), "Use with chat, view and through_seq to continue the blocks in one event.");
}

pub(super) fn history() -> Value {
    object(
        &["chat", "through_seq", "events", "coverage"],
        json!({
            "chat":link("chat"),"through_seq":sequence(),"before":positive(),"after":positive(),"coverage":{"type":"object"},
            "events":{"type":"array","items":{"type":"object","required":["seq","at","source","kind","category","data"],
                "properties":{
                    "seq":described(sequence(),"Hub recording order."),
                    "at":described(timestamp(),"Time recorded by the hub."),
                    "occurred_at":described(timestamp(),"Time first observed on the reporting machine. Clocks can differ."),
                    "clock":choices(&["hub","worker","unknown"]),
                    "replayed":described(json!({"type":"boolean"}),"Buffered by the worker and sent on reconnect."),
                    "title_check":{"type":"object","description":"Chat titles and saved context in timeline only."},
                    "text":{"type":"string","description":"Conversation text in timeline only."},"omitted_chars":positive()}}}
        }),
    )
}

pub(super) fn blocks() -> Value {
    object(
        &["chat", "through_seq", "seq", "blocks", "block_count"],
        json!({
            "chat":link("chat"),"through_seq":sequence(),"seq":positive(),"block_count":positive(),
            "blocks":{"type":"array","items":{"type":"object"}},"block_cursor":{"type":"object"}
        }),
    )
}

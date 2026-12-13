use serde_json::{Value, json};

use crate::tools::schema::{choices, link, object};

pub(super) fn definition(name: &str, title: &str, description: &str, input: Value, output: Value) -> Value {
    let mut tool = json!({
        "name": name, "title": title, "description": description,
        "annotations":{"readOnlyHint":true, "openWorldHint":false}
    });
    tool["inputSchema"] = input;
    tool["outputSchema"] = output;
    tool
}

pub(super) fn described(mut schema: Value, description: &str) -> Value {
    schema["description"] = json!(description);
    schema
}

pub(super) fn workspace_input() -> Value {
    described(link("workspace"), "The workspace's link.")
}

pub(super) fn chat_input() -> Value {
    described(link("chat"), "The chat's link. Leave out for this chat.")
}

pub(super) fn starter() -> Value {
    json!({"oneOf":[link("chat"), choices(&["person", "unknown"])]})
}

pub(super) fn sender() -> Value {
    json!({"oneOf":[link("chat"), choices(&["person", "roundhouse", "unknown"])]})
}

pub(super) fn until() -> Value {
    choices(&["done", "checks", "required_checks", "all_checks", "merged", "unknown"])
}

pub(super) fn setup() -> Value {
    object(
        &["state"],
        json!({
            "state":choices(&["not_started","running","failed","succeeded","unknown"]),
            "exit_code":{"type":"integer"}
        }),
    )
}

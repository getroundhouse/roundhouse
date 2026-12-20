use serde_json::{Value, json};

use crate::hub::tools::mcp::schema::{choices, link, object, positive, text, until};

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

pub(super) fn project_filter() -> Value {
    described(link("project"), "Use a project link from list_projects. Omit to include all projects on this hub.")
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

pub(super) fn setup() -> Value {
    object(
        &["state"],
        json!({
            "state":choices(&["not_started","running","failed","succeeded","unknown"]),
            "exit_code":{"type":"integer"}
        }),
    )
}

pub(super) fn news() -> Value {
    let happened = choices(&[
        "checks_failed",
        "conflicts",
        "changes_requested",
        "left_queue",
        "draft",
        "needs_rebase",
        "stack_changed",
        "unavailable",
        "reached",
        "closed",
        "gone",
        "timed_out",
        "stopped_by_person",
        "prompt_taken",
        "prompt_dropped",
        "settings_refused",
        "chat_not_started",
        "not_made",
        "cut_off",
        "turn_ended",
        "turn_stopped",
        "failed",
        "asked",
        "proposed",
        "plan_waiting",
        "permission_requested",
        "chat_closed",
        "workspace_archived",
        "unknown",
    ]);
    let mut schema = object(
        &["from", "follow_id", "happened", "follow_ended"],
        json!({
            "get_transcript_before":positive(),"chat_follow_id":text(),"background":super::chats::background(),
            "failure":super::chats::failure(),"stopped_by":starter(),"question_id":text(),"question_count":positive(),
            "first_question":text(),"omitted_chars":positive(),"proposal":link("proposal"),"revision":positive(),
            "title":text(),"requires_person":{"const":true},"what":text(),
            "instruction":text(), "from":choices(&["roundhouse"]),
            "follow_id":text(), "happened":happened, "follow_ended":{"type":"boolean"},
            "pull_request":positive(), "pull_requests":{"type":"array","items":positive()},
            "checks":{"type":"array","items":text()}, "until":until(), "workspace":link("workspace"), "chat":link("chat"),
            "name":text(), "setup":setup(), "reason":text(), "why":text()
        }),
    );
    schema["allOf"] = json!([
        {"if":{"properties":{"happened":{"const":"checks_failed"}},"required":["happened"]},
         "then":{"required":["pull_request","checks"]}},
        {"if":{"properties":{"happened":{"const":"reached"}},"required":["happened"]},
         "then":{"required":["until","pull_requests"]}}
    ]);
    schema
}

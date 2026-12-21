use protocol::model::AgentKind;
use serde_json::{Value, json};

use super::fields::{definition, described};
use crate::hub::tools::mcp::schema::{choices, link, object, positive, text};

fn agents() -> Value {
    choices(&AgentKind::ALL.map(AgentKind::as_str))
}

fn input() -> Value {
    let mut schema = object(
        &[],
        json!({
            "project":described(link("project"), "New workspace in this project. Defaults to this workspace's project."),
            "provider":described(text(), "Machine provider for a new workspace. Defaults to the project's provider."),
            "workspace":described(link("workspace"), "New chat in this workspace. Omit project and provider."),
            "after":described(positive(), "Pass after from the previous page with the same inputs to continue.")
        }),
    );
    schema["not"] = json!({"required":["workspace"], "anyOf":[{"required":["project"]},{"required":["provider"]}]});
    schema
}

pub(in crate::hub::tools::mcp::reads) fn model_scale() -> Value {
    let fields = json!({"agent":agents(),"model":text(),"effort":text(),"speed":text(),"selection_id":text()});
    let resolved = object(&["agent", "model", "speed", "selection_id"], fields.clone());
    let mut choice = object(&["agent", "model", "available"], fields);
    choice["properties"]["available"] = json!({"type":"boolean"});
    let level = object(
        &["level", "choices", "resolved"],
        json!({
            "level":positive(), "resolved":{"anyOf":[resolved,{"type":"null"}]},
            "choices":{"type":"array","items":choice}
        }),
    );
    definition(
        "get_model_scale",
        "Get model scale",
        "Previews the person's starting level and ordered choices for start_workspace and start_chat. Each level resolves to its first available choice across all pages, or null. Pass the level number as model_scale_level to follow that order at start time, or copy a selection_id for one specific choice.",
        input(),
        object(
            &["default_level", "levels"],
            json!({"default_level":positive(),
            "levels":{"type":"array","items":level},"after":positive()}),
        ),
    )
}

pub(in crate::hub::tools::mcp::reads) fn model_catalog() -> Value {
    let mut input = input();
    input["properties"]["agent"] = described(agents(), "Show only this agent.");
    let unavailable = object(&["agent", "reason"], json!({"agent":agents(),"reason":text()}));
    let labels = object(&["id", "label"], json!({"id":text(),"label":text()}));
    let selection = object(&["selection_id", "speed"], json!({"selection_id":text(),"speed":text(),"effort":text()}));
    let model = object(
        &["agent", "model", "label", "efforts", "speeds", "usual_speed", "selections"],
        json!({"agent":agents(),"model":text(),"label":text(),"resolves_to":text(),
            "efforts":{"type":"array","items":labels}, "default_effort":text(),
            "speeds":{"type":"array","items":labels}, "usual_speed":text(),
            "selections":{"type":"array","items":selection}}),
    );
    definition(
        "get_model_catalog",
        "Get model catalog",
        "Lists available models at the destination. Copy a selection_id into start_workspace or start_chat to request its agent, model, effort and speed. An alias follows the agent's choice of version. Its resolves_to model has separate IDs to pin that version.",
        input,
        object(
            &["models", "unavailable_agents"],
            json!({"models":{"type":"array","items":model},
            "unavailable_agents":{"type":"array","items":unavailable},"after":positive()}),
        ),
    )
}

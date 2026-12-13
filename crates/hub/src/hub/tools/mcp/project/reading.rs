use protocol::worker::ProjectRead;
use serde_json::{Value, json};

use super::super::{Called, Caller};
use crate::hub::tools::mcp::schema::{object, text};
use crate::hub::tools::mcp::values::optional;

pub(in super::super) const NAME: &str = "get_project";

const DESCRIPTION: &str = "Reads this project: its name, and its repositories, with the one this workspace is in.";

pub(in super::super) fn definition() -> Value {
    json!({
        "name": NAME,
        "title": "Get the project",
        "outputSchema":object(&["name","current_repository","repositories"],json!({
            "name":text(), "current_repository":{"type":["string","null"]},
            "repositories":{"type":"array","items":object(&["name"],json!({"name":text(),"github":text()}))}
        })),
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

pub(in super::super) async fn call(caller: &Caller<'_>) -> Called {
    match caller.hub.project_for_agent(&caller.session.workspace_id).await {
        Ok(project) => Called::record(describe(&project)),
        Err(e) => Called::error("read_failed", format!("Roundhouse couldn't read this project: {}", e.message)),
    }
}

pub(super) fn describe(project: &ProjectRead) -> Value {
    let current = project.repositories.iter().find(|r| r.asking).map(|r| &r.name);
    let repositories: Vec<_> =
        project.repositories.iter().map(|r| optional(json!({"name":r.name, "github":r.github}))).collect();
    json!({"name":project.name,"current_repository":current,"repositories":repositories})
}

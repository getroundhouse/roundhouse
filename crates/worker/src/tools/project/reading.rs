use protocol::client::ErrorCode;
use protocol::model::SessionId;
use protocol::worker::{ProjectRead, ReadProject};
use serde_json::{Value, json};

use super::super::mcp::Called;
use crate::asks::Asks;

pub(in super::super) const NAME: &str = "get_project";

const DESCRIPTION: &str = "Reads this project: its name, and its repositories, with the one this workspace is in.";

pub(in super::super) fn definition() -> Value {
    json!({
        "name": NAME,
        "title": "Get the project",
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

pub(in super::super) async fn call(asks: &Asks, session_id: &SessionId) -> Called {
    match asks.ask(session_id.clone(), ReadProject).await {
        Ok(project) => Called::text(describe(&project)),
        Err(e) => {
            let why = if e.code == ErrorCode::Unsupported { "this hub can't until it's updated." } else { &e.message };
            Called::failed(format!("Roundhouse couldn't read this project: {why}"))
        }
    }
}

pub(super) fn describe(project: &ProjectRead) -> String {
    let heading = if project.repositories.len() == 1 { "Its repository:" } else { "Its repositories:" };
    let mut lines = vec![format!("This project is {}. {heading}", project.name)];
    lines.extend(project.repositories.iter().map(|repository| {
        let github = repository.github.as_ref().map_or_else(String::new, |name| format!(", {name} on GitHub"));
        let asking = if repository.asking { " This workspace is in it." } else { "" };
        format!("- {}{github}.{asking}", repository.name)
    }));
    lines.join("\n")
}

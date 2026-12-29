use protocol::client::ApiError;
use protocol::worker::ProjectRead;
use serde_json::{Value, json};

use super::super::{Called, Caller};
use crate::hub::tools::mcp::schema::{object, text};
use crate::hub::tools::mcp::values::optional;

pub(in super::super) const NAME: &str = "get_project";

const DESCRIPTION: &str = "Reads this project's repositories, the one this workspace is in and the image script, workspace size and latest build on each provider with base images. Scripts run once from the folder containing all repository worktrees. `aws` has the role its agents use, whether the role works now, and what it needs to trust in AWS. Workspaces on Local use the machine's AWS login unless a person chose projects' roles there. Use configure_project with a setting's revision to request a change.";

pub(in super::super) fn definition() -> Value {
    json!({
        "name": NAME,
        "title": "Get the project",
        "outputSchema": output(),
        "description": DESCRIPTION,
        "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

pub(super) fn output() -> Value {
    object(
        &["name", "current_repository", "repositories", "aws"],
        json!({
            "name":text(), "current_repository":{"type":["string","null"]},
            "images":{"type":"array","items":object(&["provider","revision","script","size","latest"], json!({
                "provider":text(), "revision":text(), "script":text(),
                "size":{"type":["object","null"]}, "latest":{"type":["object","null"]}
            }))},
            "repositories":{"type":"array","items":object(&["name"],json!({"name":text(),"github":text()}))},
            "aws":object(&["revision","role"],json!({
                "revision":text(), "role":{"type":["object","null"]},
                "works":{"type":"boolean"}, "problem":text(), "next":text(),
                "trust":object(&["provider_url","audience","policy"],json!({
                    "provider_url":text(), "audience":text(), "policy":{"type":"object"}
                }))
            }))
        }),
    )
}

pub(in super::super) async fn call(caller: &Caller<'_>) -> Called {
    match read(caller).await {
        Ok(project) => Called::record(project),
        Err(e) => Called::error("read_failed", format!("Roundhouse couldn't read this project: {}", e.message)),
    }
}

pub(super) async fn read(caller: &Caller<'_>) -> Result<Value, ApiError> {
    let workspace = &caller.session.workspace_id;
    let (project, aws) =
        tokio::try_join!(caller.hub.project_for_agent(workspace), caller.hub.aws_for_agent(workspace))?;
    let mut read = describe(&project);
    read["aws"] = json!(aws);
    Ok(read)
}

pub(super) fn describe(project: &ProjectRead) -> Value {
    let current = project.repositories.iter().find(|r| r.asking).map(|r| &r.name);
    let repositories: Vec<_> =
        project.repositories.iter().map(|r| optional(json!({"name":r.name, "github":r.github}))).collect();
    let mut value = json!({
        "name":project.name, "current_repository":current, "repositories":repositories
    });
    if !project.images.is_empty() {
        value["images"] = json!(project.images);
    }
    value
}

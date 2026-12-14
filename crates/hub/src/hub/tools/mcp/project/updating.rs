use protocol::client::ApiError;
use protocol::rpc::Retry;
use protocol::worker::AskReply;
pub(in super::super) use protocol::worker::UPDATE_PROJECT as UPDATE;
use serde_json::{Map, Value, json};

use super::super::{Called, Caller, call_of, key_of};
use crate::hub::tools::project::UpdateProject;

pub(in super::super) fn change() -> Value {
    json!({
        "name":UPDATE,
        "title":"Request a base image change",
        "description":"Ask the person to save an image script and rebuild this project on one named provider. Read get_project first. Give the complete shell script, run once in the parent folder containing all repository worktrees. Include no secrets. Only the person can approve this exact change.",
        "inputSchema":{"type":"object","properties":{
            "provider":{"type":"string","description":"The configured name from get_project."},
            "revision":{"type":"integer","description":"The project revision from get_project."},
            "script":{"type":"string","description":"The complete replacement image script, empty to remove it."},
            "reason":{"type":"string","description":"Explain why this changes future workspaces."}
        },"required":["provider","revision","script","reason"],"additionalProperties":false},
        "outputSchema":super::super::schema::object(&["message"],json!({"message":{"type":"string"}})),
        "annotations":{"readOnlyHint":false,"openWorldHint":true}
    })
}

pub(in super::super) async fn update(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let args = params.get("arguments").cloned().unwrap_or_default();
    let change = match serde_json::from_value::<UpdateProject>(args) {
        Ok(change) => change,
        Err(error) => return Called::error("invalid_input", error.to_string()),
    };
    let key = key_of(call_of(params).as_ref(), &caller.key);
    match apply(caller, key.as_str(), change).await {
        Ok(_) => Called::record(json!({
            "message":"The person approved this script. The hub saved it and started a rebuild. Check get_project for its result."
        })),
        Err(error) => Called::error("change_failed", error.message),
    }
}

// Concurrent retries share one approval. After saving, the project revision rejects any replay.
async fn apply(caller: &Caller<'_>, key: &str, change: UpdateProject) -> Result<AskReply, ApiError> {
    let session = caller.session;
    let retry = Retry::Keyed { method: UPDATE, key, scope: None };
    let attempt = caller
        .hub
        .worker_attempts
        .enter(Some(session.id.as_str()), retry, false, &change)?
        .ok_or_else(|| crate::error::internal("a project change needs a key"))?;
    attempt
        .run(async || {
            caller.hub.update_project(&session.workspace_id, &session.id, change).await.map(AskReply::ProjectRead)
        })
        .await
}

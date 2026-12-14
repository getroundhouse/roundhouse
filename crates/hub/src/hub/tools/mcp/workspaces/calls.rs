use protocol::client::ErrorCode;
use protocol::model::AskKey;
use protocol::worker::{StartWorkspace, ToolFileKind};
use serde_json::{Map, Value, json};

use super::brief::{self, text};
use super::said::{refused, started};
use crate::hub::tools::mcp::{Called, Caller, call_of, key_of};

pub(in crate::hub::tools::mcp) const START: &str = "start_workspace";

const DESCRIPTION: &str = "Starts a workspace in this project, with its own branch and a chat whose agent gets your \
    prompt once setup is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in \
    this chat when the prompt is taken, or why it wasn't. Each call starts another workspace. Use stop_following with follow_id to \
    stop waiting.";

pub(in crate::hub::tools::mcp) fn definition() -> Value {
    let mut fields = brief::fields(
        "repository",
        &json!({"type":"string", "description":"One of this project's repositories, by name, as get_project lists them. Needed only when it has more than one."}),
    );
    fields["follow"]["description"] = json!(
        "Also follow the new chat before it receives the prompt. This call returns the startup follow_id. Startup news gives the separate chat_follow_id once the chat exists. Stopping one leaves the other alone."
    );
    fields["base"] = json!({"type":"string", "description":"The branch or commit to start from, if not the repository's default branch."});
    let input = crate::hub::tools::mcp::schema::object(&["prompt"], fields);
    json!({
        "name": START,
        "title": "Start a workspace",
        "description": DESCRIPTION,
        "inputSchema": input,
        "outputSchema": crate::hub::tools::mcp::follows::workspace_schema(),
        // It adds a workspace and a chat to what the hub keeps, as proposing adds a proposal, and each call adds another.
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
    })
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again starts one workspace. The files it names are
/// read from the caller's worktree as they are now.
pub(in crate::hub::tools::mcp) async fn start(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    let (mut asked, paths) = match arguments(params, &caller.key) {
        Ok(read) => read,
        Err(why) => return refused("invalid_input", &why),
    };
    let session = caller.session;
    if !paths.is_empty() {
        // A retry must still find the start after the agent has moved or removed the files.
        match caller.hub.previous_start(&session.id, &asked.key).await {
            Ok(Some(earlier)) => return started(&earlier),
            Ok(None) => {}
            Err(error) => return refused("refused", &error.message),
        }
        asked.attachments = match caller.files(ToolFileKind::Required, paths).await {
            Ok(files) => files.into_iter().map(|file| file.contents).collect(),
            Err(error) if error.code == ErrorCode::InvalidRequest => return refused("invalid_input", &error.message),
            Err(_) => return refused("refused", "the worker couldn't send the files"),
        };
    }
    match caller.hub.start_workspace(&session.workspace_id, session.id.clone(), asked).await {
        Ok(answer) => started(&answer),
        Err(error) => refused("refused", &error.message),
    }
}

pub(super) fn arguments(
    params: &Map<String, Value>,
    fallback: &AskKey,
) -> Result<(StartWorkspace, Vec<String>), String> {
    let (args, brief) = brief::read(params, &["repository", "base"])?;
    let call = call_of(params);
    let asked = StartWorkspace {
        follow_chat: brief.follow,
        prompt: brief.prompt,
        attachments: Vec::new(),
        repository: text(args, "repository")?,
        agent: brief.agent,
        model: brief.model,
        effort: brief.effort,
        mode: brief.mode,
        base_ref: text(args, "base")?,
        key: key_of(call.as_ref(), fallback),
        call,
    };
    Ok((asked, brief.files))
}

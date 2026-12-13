use protocol::attachment::MAX_PER_PROMPT;
use protocol::client::ErrorCode;
use protocol::model::AskKey;
use protocol::worker::{StartWorkspace, ToolFileKind};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::files;
use super::said::{refused, started};
use crate::hub::tools::mcp::{Called, Caller, call_of, key_of};

pub(in crate::hub::tools::mcp) const START: &str = "start_workspace";

const DESCRIPTION: &str = "Starts a workspace in this project, with its own branch and a chat whose agent gets your \
    prompt once setup is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in \
    this chat when the prompt is taken, or why it wasn't. Each call starts another workspace. Use stop_following with the follow link to \
    stop waiting.";

/// Each input the tool takes.
const INPUTS: [&str; 8] = ["prompt", "files", "repository", "agent", "model", "effort", "mode", "base"];

pub(in crate::hub::tools::mcp) fn definition() -> Value {
    let input = json!({
        "type": "object",
        "properties": {
            "prompt": { "type": "string", "description": "What the new chat's agent is sent first." },
            "files": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_PER_PROMPT,
                "description": "Files in your worktree that the prompt carries, by path." },
            "repository": { "type": "string",
                "description": "One of this project's repositories, by name, as get_project lists them. Needed only when it has more than one." },
            "agent": { "type": "string", "enum": ["claude", "codex", "antigravity"],
                "description": "The agent the new chat runs." },
            "model": { "type": "string", "description": "A model the agent offers in this project." },
            "effort": { "type": "string", "description": "An effort the model takes." },
            "mode": { "type": "string", "enum": ["full_access", "plan"],
                "description": "The new chat's mode." },
            "base": { "type": "string",
                "description": "The branch or commit to start from, if not the repository's default branch." },
        },
        "required": ["prompt"],
        "additionalProperties": false,
    });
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
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give a prompt")?;
    if let Some(unknown) = args.keys().find(|key| !INPUTS.contains(&key.as_str())) {
        return Err(format!("it takes no {unknown}"));
    }
    let prompt = text(args, "prompt")?.ok_or("give a prompt")?;
    let paths = files::paths(args)?;
    let call = call_of(params);
    let asked = StartWorkspace {
        prompt,
        attachments: Vec::new(),
        repository: text(args, "repository")?,
        agent: text(args, "agent")?,
        model: text(args, "model")?,
        effort: text(args, "effort")?,
        mode: text(args, "mode")?,
        base_ref: text(args, "base")?,
        key: key_of(call.as_ref(), fallback),
        call,
    };
    Ok((asked, paths))
}

/// The input `name`, written as text, as what it names, with `null` as none.
fn text<T: DeserializeOwned>(args: &Map<String, Value>, name: &str) -> Result<Option<T>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(given @ Value::String(_)) => {
            serde_json::from_value(given.clone()).map(Some).map_err(|e| format!("{name} can't be read: {e}"))
        }
        Some(_) => Err(format!("{name} is text")),
    }
}

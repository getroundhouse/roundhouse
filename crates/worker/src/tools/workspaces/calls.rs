use protocol::model::SessionId;
use protocol::worker::StartWorkspace;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::said::{refused, refused_by_hub, started, unheard};
use crate::asks::Asks;
use crate::tools::mcp::Called;
use crate::tools::{call_of, key_of};

pub(in crate::tools) const START: &str = "start_workspace";

const DESCRIPTION: &str = "Starts a workspace in this project, with its own branch and a chat whose agent gets your \
    prompt once setup is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in \
    this chat when the prompt is taken, or why it wasn't. Each call starts another workspace.";

/// Each input the tool takes.
const INPUTS: [&str; 7] = ["prompt", "repository", "agent", "model", "effort", "mode", "base"];

pub(in crate::tools) fn definition() -> Value {
    let input = json!({
        "type": "object",
        "properties": {
            "prompt": { "type": "string", "description": "What the new chat's agent is sent first." },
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
        // It adds a workspace and a chat to what the hub keeps, as proposing adds a proposal, and each call adds another.
        "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false },
    })
}

/// Keyed by the agent's call when its CLI names it, so a hub asked again starts one workspace.
pub(in crate::tools) async fn start(asks: &Asks, session: &SessionId, params: &Map<String, Value>) -> Called {
    let asked = match arguments(params) {
        Ok(asked) => asked,
        Err(why) => return refused(&why),
    };
    match asks.heard(session.clone(), asked).await {
        Ok(Ok(answer)) => started(&answer),
        Ok(Err(refusal)) => refused(&refused_by_hub(&refusal)),
        Err(not_heard) => unheard(&not_heard),
    }
}

/// What the call was given, or why it's refused before the hub is asked, as a sentence without its full stop.
pub(super) fn arguments(params: &Map<String, Value>) -> Result<StartWorkspace, String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give a prompt")?;
    if let Some(unknown) = args.keys().find(|key| !INPUTS.contains(&key.as_str())) {
        return Err(format!("it takes no {unknown}"));
    }
    let prompt = text(args, "prompt")?.ok_or("give a prompt")?;
    let call = call_of(params);
    Ok(StartWorkspace {
        prompt,
        repository: text(args, "repository")?,
        agent: text(args, "agent")?,
        model: text(args, "model")?,
        effort: text(args, "effort")?,
        mode: text(args, "mode")?,
        base_ref: text(args, "base")?,
        key: key_of(call.as_ref()),
        call,
    })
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

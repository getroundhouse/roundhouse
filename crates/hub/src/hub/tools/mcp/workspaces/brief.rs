//! Inputs shared by starting a workspace and starting a chat in one.
use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ModelName};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::super::files;

#[derive(Serialize)]
pub(super) struct Brief {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) follow: bool,
    pub(super) prompt: String,
    pub(super) files: Vec<String>,
    pub(super) agent: Option<AgentKind>,
    pub(super) model: Option<ModelName>,
    pub(super) effort: Option<Effort>,
    pub(super) mode: Option<ModeChoice>,
}

pub(super) fn fields(target: &str, field: &Value) -> Value {
    json!({
        "prompt": { "type": "string", "description": "What the new chat's agent is sent first." },
        "files": files::schema(), "follow": super::super::follows::option(),
        (target): field,
        "agent": { "type": "string", "enum": ["claude", "codex", "antigravity"],
            "description": "The agent the new chat runs." },
        "model": { "type": "string", "description": "A model the agent offers in the destination project." },
        "effort": { "type": "string", "description": "An effort the model takes." },
        "mode": { "type": "string", "enum": ["full_access", "plan"],
            "description": "The new chat's mode." },
    })
}

pub(super) fn read<'a>(
    params: &'a Map<String, Value>,
    extra: &[&str],
) -> Result<(&'a Map<String, Value>, Brief), String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give a prompt")?;
    let shared = ["prompt", "files", "follow", "agent", "model", "effort", "mode"];
    if let Some(unknown) = args.keys().find(|key| !shared.contains(&key.as_str()) && !extra.contains(&key.as_str())) {
        return Err(format!("it takes no {unknown}"));
    }
    let brief = Brief {
        follow: match args.get("follow") {
            None => false,
            Some(flag) => flag.as_bool().ok_or("follow is a boolean")?,
        },
        prompt: text(args, "prompt")?.ok_or("give a prompt")?,
        files: files::paths(args)?,
        agent: text(args, "agent")?,
        model: text(args, "model")?,
        effort: text(args, "effort")?,
        mode: text(args, "mode")?,
    };
    Ok((args, brief))
}

/// The input `name`, written as text, as what it names, with `null` as none.
pub(super) fn text<T: DeserializeOwned>(args: &Map<String, Value>, name: &str) -> Result<Option<T>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(given @ Value::String(_)) => {
            serde_json::from_value(given.clone()).map(Some).map_err(|e| format!("{name} can't be read: {e}"))
        }
        Some(_) => Err(format!("{name} is text")),
    }
}

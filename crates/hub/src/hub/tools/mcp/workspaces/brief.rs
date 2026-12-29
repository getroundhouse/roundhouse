//! Inputs shared by starting a workspace and starting a chat in one.
use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::Speed;
use protocol::model::Title;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::super::{files, schema, selection};
use crate::hub::agents::StartModel;

#[derive(Serialize)]
pub(super) struct Brief {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) follow: bool,
    pub(super) prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) initial_title: Option<Title>,
    pub(super) files: Vec<String>,
    pub(super) model: StartModel,
    pub(super) mode: Option<ModeChoice>,
}

pub(super) fn fields(target: &str, field: &Value) -> Value {
    json!({
        "prompt": { "type": "string", "description": "What the new chat's agent is sent first." },
        "initial_title": {
            "type": "string", "minLength": 1, "maxLength": Title::MOST_TYPED_CHARS,
            "description": "A short title for the new chat alone. Omit to generate one from the prompt. Automatic updates can still change it."
        },
        "files": files::schema(), "follow": super::super::follows::option(),
        (target): field,
        "model_scale_level": { "type":"integer", "minimum":1,
            "description": "Pass a requested level directly. Roundhouse uses the first available choice at that level on the person's model scale. Omit both model_scale_level and selection_id to use the starting level for new workspaces." },
        "speed": { "type":"string", "minLength":1,
            "description": "Preferred speed ID for a level, including the default level. Falls back to an available speed. Omit for the person's usual speed." },
        "selection_id": { "type":"string", "minLength":1,
            "description": "Copy a matching ID from get_model_catalog or get_model_scale for the destination. It specifies the agent, model, effort and speed. Omit model_scale_level and speed." },
        "mode": { "type": "string", "enum": ["full_access", "plan"],
            "description": "The new chat's mode." },
    })
}

pub(super) fn input(fields: Value) -> Value {
    let mut input = schema::object(&["prompt"], fields);
    input["not"] =
        json!({"required":["selection_id"], "anyOf":[{"required":["model_scale_level"]},{"required":["speed"]}]});
    input
}

fn model(args: &Map<String, Value>) -> Result<StartModel, String> {
    if let Some(value) = args.get("selection_id") {
        if args.contains_key("model_scale_level") || args.contains_key("speed") {
            return Err(
                "selection_id already includes the model, effort and speed. Omit model_scale_level and speed.".into()
            );
        }
        return value
            .as_str()
            .and_then(selection::read)
            .map(StartModel::Explicit)
            .ok_or_else(|| "Copy a selection_id from get_model_catalog or get_model_scale.".into());
    }
    let level_number = args
        .get("model_scale_level")
        .map(|value| {
            value
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or("model_scale_level must be a positive whole number. See get_model_scale.")
        })
        .transpose()?;
    let speed = args
        .get("speed")
        .map(|value| {
            value
                .as_str()
                .map(|s| Speed::from(s.to_owned()))
                .filter(|speed| speed.id().is_some())
                .ok_or("speed is a speed ID from get_model_catalog")
        })
        .transpose()?;
    Ok(StartModel::Scale { level_number, speed })
}

pub(super) fn read<'a>(
    params: &'a Map<String, Value>,
    extra: &[&str],
) -> Result<(&'a Map<String, Value>, Brief), String> {
    let args = params.get("arguments").and_then(Value::as_object).ok_or("give a prompt")?;
    let shared = ["prompt", "initial_title", "files", "follow", "model_scale_level", "speed", "selection_id", "mode"];
    if let Some(unknown) = args.keys().find(|key| !shared.contains(&key.as_str()) && !extra.contains(&key.as_str())) {
        if matches!(unknown.as_str(), "level" | "agent" | "model" | "effort" | "catalog_id") {
            return Err("Use model_scale_level or copy a complete selection_id from get_model_catalog.".into());
        }
        return Err(format!("it takes no {unknown}"));
    }
    let brief = Brief {
        follow: match args.get("follow") {
            None => false,
            Some(flag) => flag.as_bool().ok_or("follow is a boolean")?,
        },
        prompt: text(args, "prompt")?.ok_or("give a prompt")?,
        initial_title: text::<String>(args, "initial_title")?
            .as_deref()
            .map(Title::typed)
            .transpose()
            .map_err(|error| format!("initial_title: {error}"))?,
        files: files::paths(args)?,
        model: model(args)?,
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

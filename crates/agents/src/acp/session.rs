use protocol::attachment::AttachmentFile;
use protocol::prompt::Prompt;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ToolServers;

const PROTOCOL_VERSION: u32 = 1;

/// With `fs` and `terminal` off, the server runs its own file and terminal tools.
pub(crate) fn initialize_params(client_name: &str, client_version: &str) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientInfo": { "name": client_name, "version": client_version },
        "clientCapabilities": {
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "elicitation": { "form": true }
        }
    })
}

/// The bearer token goes in a header, which keeps it off the command line and off disk.
pub(crate) fn mcp_http_servers(tools: &ToolServers) -> Vec<Value> {
    let server = |(name, url, authorization)| {
        let headers = json!([{ "name": "Authorization", "value": authorization }]);
        json!({ "type": "http", "name": name, "url": url, "headers": headers })
    };
    tools.with_authorization().map(server).collect()
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitializeResponse {
    #[serde(default)]
    agent_info: Option<AgentInfo>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentInfo {
    #[serde(default)]
    version: Option<String>,
}

pub(crate) fn parse_agent_version(value: &Value) -> Option<String> {
    serde_json::from_value::<InitializeResponse>(value.clone())
        .ok()
        .and_then(|response| response.agent_info)
        .and_then(|info| info.version)
        .filter(|version| !version.is_empty())
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionResponse {
    #[serde(default)]
    pub(crate) session_id: String,
    #[serde(default)]
    pub(crate) config_options: Vec<ConfigOption>,
    #[serde(default)]
    pub(crate) models: Option<SessionModels>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionModels {
    #[serde(default)]
    pub(crate) available_models: Vec<AvailableModel>,
    #[serde(default)]
    pub(crate) current_model_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AvailableModel {
    #[serde(default)]
    pub(crate) model_id: String,
    #[serde(default)]
    pub(crate) name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigOption {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) category: Option<String>,
    #[serde(default)]
    pub(crate) current_value: Option<String>,
    #[serde(default)]
    pub(crate) options: Vec<ConfigChoice>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigChoice {
    #[serde(default)]
    pub(crate) value: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: Option<String>,
}

pub(crate) fn parse_session_response(value: &Value) -> Option<SessionResponse> {
    serde_json::from_value::<SessionResponse>(value.clone()).ok().filter(|r| !r.session_id.is_empty())
}

pub(crate) fn config_offers_value(options: &[ConfigOption], config_id: &str, target: &str) -> bool {
    options
        .iter()
        .find(|option| option.id == config_id)
        .is_some_and(|option| option.options.iter().any(|choice| choice.value == target))
}

/// Reads the files it gives in full.
pub(crate) fn prompt_blocks(prompt: &Prompt<AttachmentFile>, hidden_context: Option<&str>) -> Vec<Value> {
    let mut content: Vec<Value> =
        crate::told::before(prompt, hidden_context).map(|told| json!({ "type": "text", "text": told })).collect();
    content.extend(crate::attachments::file_content_blocks(prompt, |media_type, data| {
        json!({
            "type": "image",
            "mimeType": media_type.mime(),
            "data": data.to_base64(),
        })
    }));
    if prompt.says_anything() || content.is_empty() {
        content.push(json!({ "type": "text", "text": prompt.text }));
    }
    content
}

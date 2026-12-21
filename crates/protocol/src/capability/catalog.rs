//! What a chat can show about a server's tools. A schema's examples, defaults and arbitrary metadata stay out of
//! the report. A CLI can also list a tool by name alone.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::setup::ToolServerState;

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ServerTool {
    #[n(1)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub inputs: Vec<ToolInput>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToolInput {
    #[n(1)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub kind: Option<String>,
    #[n(3)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub description: Option<String>,
}

// Descriptions can run to pages, and one observation travels whole with every change. Keep the names if the
// descriptions don't fit and the count alone if even the names don't fit.
const MAX_TOOLS: usize = 512;
const MAX_INPUTS: usize = 128;
const MAX_NAME: usize = 512;
const MAX_DESCRIPTION: usize = 16 * 1024;
const MAX_CATALOG: usize = 512 * 1024;

impl ServerTool {
    pub fn named(name: &str) -> Option<Self> {
        Some(Self { name: label(name)?, description: None, inputs: Vec::new() })
    }

    pub fn from_mcp(value: &Value) -> Option<Self> {
        Self::definition(value["name"].as_str()?, value)
    }

    /// A CLI may key its definitions by name instead of listing it with each tool.
    pub fn definition(name: &str, value: &Value) -> Option<Self> {
        let mut tool = Self::named(name)?;
        tool.description = description(value);
        tool.inputs = inputs(&value["inputSchema"]).unwrap_or_default();
        Some(tool)
    }

    pub fn catalog(values: &[Value]) -> Arc<[Self]> {
        Self::collect(values.iter().map(Self::from_mcp))
    }

    /// One invalid or ambiguous name would make the list disagree with the count.
    pub fn collect(tools: impl Iterator<Item = Option<Self>>) -> Arc<[Self]> {
        let mut found = Vec::new();
        let mut remaining = MAX_CATALOG;
        let mut names_only = false;
        for tool in tools {
            let Some(mut tool) = tool.filter(|_| found.len() < MAX_TOOLS) else { return Arc::default() };
            if !names_only {
                if let Some(left) = remaining.checked_sub(tool.weight()) {
                    remaining = left;
                } else {
                    names_only = true;
                    found.iter_mut().for_each(Self::clear_details);
                }
            }
            if names_only {
                tool.clear_details();
            }
            found.push(tool);
        }
        found.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        if found.windows(2).any(|pair| pair[0].name == pair[1].name) {
            return Arc::default();
        }
        found.into()
    }

    fn clear_details(&mut self) {
        self.description = None;
        self.inputs = Vec::new();
    }

    /// Include field overhead for servers listing many very short names.
    fn weight(&self) -> usize {
        let input_size = |input: &ToolInput| {
            64 + input.name.len()
                + input.kind.as_ref().map_or(0, String::len)
                + input.description.as_ref().map_or(0, String::len)
        };
        48 + self.name.len()
            + self.description.as_ref().map_or(0, String::len)
            + self.inputs.iter().map(input_size).sum::<usize>()
    }
}

fn label(name: &str) -> Option<String> {
    (name.len() <= MAX_NAME && !name.trim().is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

fn description(value: &Value) -> Option<String> {
    let text = value["description"].as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if text.len() > MAX_DESCRIPTION {
        return Some(format!("{}…", &text[..text.floor_char_boundary(MAX_DESCRIPTION)]));
    }
    Some(text.to_owned())
}

fn inputs(schema: &Value) -> Option<Vec<ToolInput>> {
    let properties = schema["properties"].as_object()?;
    let required = schema["required"].as_array().map_or(&[][..], Vec::as_slice);
    if properties.len() > MAX_INPUTS || required.len() > MAX_INPUTS {
        return None;
    }
    properties
        .iter()
        .map(|(key, property)| {
            Some(ToolInput {
                name: label(key)?,
                kind: kind(property),
                required: required.iter().any(|name| name == key),
                description: description(property),
            })
        })
        .collect()
}

/// Describe a union only when each arm says its type. Never follow references.
fn kind(property: &Value) -> Option<String> {
    let known = |name: &str| matches!(name, "string" | "number" | "integer" | "object" | "array" | "boolean" | "null");
    if let Some(name) = property["type"].as_str() {
        return known(name).then(|| name.to_owned());
    }
    let kinds = property["type"]
        .as_array()
        .or_else(|| property["anyOf"].as_array())
        .or_else(|| property["oneOf"].as_array())?;
    if kinds.is_empty() || kinds.len() > 7 {
        return None;
    }
    let kinds = kinds
        .iter()
        .map(|kind| kind.as_str().or_else(|| kind["type"].as_str()).filter(|name| known(name)))
        .collect::<Option<Vec<_>>>()?;
    Some(kinds.join(" | "))
}

impl ToolServerState {
    /// Run once the worker has added tool definitions and icons. Keep the report well below the frame limit even
    /// after JSON escaping and leave room for other observations in a chat's snapshot.
    pub fn bound_reports(servers: &mut [Self]) {
        let mut bytes: usize = 8 * 1024 * 1024;
        for server in servers.iter_mut() {
            let catalog = server.catalog.iter().map(ServerTool::weight).sum::<usize>();
            if let Some(left) = bytes.checked_sub(catalog) {
                bytes = left;
            } else {
                server.catalog = Arc::default();
            }
        }
        for server in servers {
            let icons = server.icons.iter().map(|icon| icon.src.len() + 256).sum::<usize>();
            if let Some(left) = bytes.checked_sub(icons) {
                bytes = left;
            } else {
                server.icons = Arc::default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::capability::setup::{ServerIcon, ServerState};

    #[test]
    fn a_catalog_lists_only_the_tools_and_their_input_details() {
        let find = json!({
            "name":"find",
            "description":"  Find matching items.\nSearch all collections.  ",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "text":{"type":"string","description":"The search term.","examples":["private"]},
                    "limit":{"type":["integer","null"],"default":10},
                    "cursor":{"anyOf":[{"type":"string"},{"type":"null"}]},
                    "filter":{"$ref":"#/$defs/filter"}
                },
                "required":["text"]
            },
            "outputSchema":{"description":"private"},
            "_meta":{"token":"private"}
        });
        let catalog = ServerTool::catalog(&[json!({"name":"read"}), find]);
        assert_eq!(catalog[1], ServerTool::named("read").unwrap());
        let tool = &catalog[0];
        assert_eq!(tool.name, "find");
        assert_eq!(tool.description.as_deref(), Some("Find matching items.\nSearch all collections."));
        let field = |key| tool.inputs.iter().find(|input| input.name == key).unwrap();
        assert_eq!(
            field("text"),
            &ToolInput {
                name: "text".into(),
                kind: Some("string".into()),
                required: true,
                description: Some("The search term.".into()),
            }
        );
        assert_eq!(field("limit").kind.as_deref(), Some("integer | null"));
        assert!(!field("limit").required);
        assert_eq!(field("cursor").kind.as_deref(), Some("string | null"));
        assert_eq!(field("filter").kind, None);
        assert!(!serde_json::to_string(&catalog).unwrap().contains("private"));
    }

    #[test]
    fn a_long_catalog_falls_back_to_names_then_to_just_the_count() {
        let long = json!({"description":"文".repeat(MAX_DESCRIPTION)});
        let tools =
            |total| ServerTool::collect((0..total).map(|i| ServerTool::definition(&format!("tool_{i}"), &long)));
        assert!(tools(1)[0].description.as_ref().unwrap().ends_with('…'));
        let names = tools(MAX_TOOLS);
        assert_eq!(names.len(), MAX_TOOLS);
        assert!(names.iter().all(|tool| tool.description.is_none()));
        assert!(tools(MAX_TOOLS + 1).is_empty());
        for bad in ["find", "", "one\nline"] {
            assert!(ServerTool::catalog(&[json!({"name":"find"}), json!({"name":bad})]).is_empty());
        }
    }

    #[test]
    fn a_large_report_keeps_every_count_and_prefers_catalogs_to_icons() {
        let catalog = ServerTool::collect((0..30).map(|i| {
            let mut tool = ServerTool::named(&format!("lookup_{i}"))?;
            tool.description = Some("a".repeat(MAX_DESCRIPTION));
            Some(tool)
        }));
        let icon = ServerIcon { src: "a".repeat(ServerIcon::MAX_SRC_BYTES), theme: None, sizes: vec![] };
        let server = ToolServerState {
            tools: Some(30),
            catalog,
            icons: [icon].into(),
            ..ToolServerState::new("docs".into(), ServerState::Connected)
        };
        let mut reports = vec![server; 30];
        ToolServerState::bound_reports(&mut reports);
        assert!(reports.iter().all(|report| report.tools == Some(30)));
        assert!(!reports[0].catalog.is_empty());
        assert!(reports[0].icons.is_empty());
        assert!(reports.last().unwrap().catalog.is_empty());
    }
}

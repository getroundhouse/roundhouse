//! The tool definitions and icons Codex returns for one server in `mcpServerStatus/list`.

use protocol::capability::setup::{ServerIcon, ServerTool, ToolServerState};
use serde_json::Value;

pub(super) fn describe(report: &mut ToolServerState, status: &Value) {
    if let Some(icons) = status["serverInfo"]["icons"].as_array() {
        report.icons = match status["httpOrigin"].as_str() {
            Some(origin) => ServerIcon::at_origin(icons, origin),
            None => ServerIcon::icons(icons),
        };
    }
    if status["runtimeStatus"] == "connected"
        && status["toolsError"].is_null()
        && let Some(tools) = status["tools"].as_object()
    {
        report.tools = u32::try_from(tools.len()).ok();
        report.catalog = ServerTool::collect(
            tools.iter().map(|(key, tool)| ServerTool::definition(tool["name"].as_str().unwrap_or(key), tool)),
        );
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::setup::ServerState;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_connected_server_reports_its_own_icon_and_the_definitions_its_agent_can_use() {
        let mut report = ToolServerState::new("docs".into(), ServerState::Connected);
        let connected = json!({
            "runtimeStatus":"connected",
            "tools":{
                "qualified_name":{"name":"find","description":"Find a page.","inputSchema":{"properties":{"url":{"type":"string"}}}},
                "read":{}
            },
            "httpOrigin":"https://docs.example.com",
            "httpUrl":"https://docs.example.com?key=private",
            "serverInfo":{"icons":[{"src":"https://docs.example.com/logo.png"}]}
        });
        describe(&mut report, &connected);
        assert_eq!(report.tools, Some(2));
        assert_eq!(report.catalog[0].name, "find");
        assert_eq!(report.catalog[0].description.as_deref(), Some("Find a page."));
        assert_eq!(report.catalog[0].inputs[0].name, "url");
        assert_eq!(report.catalog[1].name, "read");
        assert_eq!(report.icons[0].src, "https://docs.example.com/logo.png");
        assert!(!serde_json::to_string(&report).unwrap().contains("private"));
    }
}

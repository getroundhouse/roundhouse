#![cfg(test)]

use protocol::capability::setup::{BuiltInServer, ConnectsAgain, ServerState, ServerTool, ToolServerState};
use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::fixtures::{observed, tool_server, tool_server_needing_sign_in, tool_server_wanting_more_access};
use protocol::model::{
    AgentKind, ModelName, RunCapabilities, RunId, SessionStatus, ToolServer, ToolServerName, ToolServerUrl,
};
use protocol::worker::BrowserToolName;
use serde_json::json;
use test_hub::TestHub;

use super::super::codex_screens::models;
use super::scenarios::{chat_world, context_in};
use super::tool_servers::{answer_sign_in, page};

pub(in super::super) fn chat_servers() -> TestHub {
    let hub = codex_hub();
    context_in(&hub);
    on_codex(&hub);
    hub.tool_servers().add(&ToolServer {
        url: ToolServerUrl::stored("https://mcp.figma.com/mcp".into()),
        ..named("Design files", tool_server("figma"))
    });
    let chat = hub.last_session_id().unwrap();
    let mut browser = with_tools("browser", None, BrowserToolName::ALL.len().try_into().unwrap());
    browser.built_in = Some(BuiltInServer::Browser);
    browser.catalog = ServerTool::collect(BrowserToolName::ALL.into_iter().map(browser_tool));
    let computer = built_in("computer", BuiltInServer::Computer, &["click", "screenshot", "type"]);
    let roundhouse = built_in("roundhouse", BuiltInServer::Roundhouse, &["get_proposal", "propose", "revise_proposal"]);
    let mut figma = with_tools("design_files", Some("figma"), 2);
    figma.catalog = ServerTool::catalog(&[
        json!({"name":"get_design_context","description":"Read the design for a selection."}),
        json!({"name":"get_screenshot","description":"Capture an image of a selection."}),
    ]);
    let mut notes = with_tools("plugin:notes:notes", None, 2);
    notes.catalog = ServerTool::collect(["find_notes", "read_note"].into_iter().map(ServerTool::named));
    hub.observe(observed::tool_servers(chat, vec![browser, computer, roundhouse, figma, notes]));
    hub
}

fn built_in(name: &str, kind: BuiltInServer, tools: &[&str]) -> ToolServerState {
    let catalog = ServerTool::collect(tools.iter().copied().map(ServerTool::named));
    ToolServerState { built_in: Some(kind), catalog, ..with_tools(name, None, tools.len().try_into().unwrap()) }
}

fn browser_tool(tool: BrowserToolName) -> Option<ServerTool> {
    let description = match tool {
        BrowserToolName::Click => "Click a numbered page element.",
        BrowserToolName::Evaluate => "Run JavaScript in the current tab.",
        BrowserToolName::FillForm => "Fill in fields without submitting.",
        BrowserToolName::HandleDialog => {
            "Accept or dismiss a browser dialog.\nAnswer an alert, confirmation or prompt in this chat’s tab, then report what changed on the page."
        }
        BrowserToolName::Navigate => "Open a URL and read the page.",
        BrowserToolName::NavigateBack => "Return to the previous page.",
        BrowserToolName::PressKey => "Send a key to the focused element.",
        BrowserToolName::Scroll => "Scroll the page or a pane within it.",
        BrowserToolName::Snapshot => "List numbered links, buttons and fields.",
        BrowserToolName::Tabs => "List tabs or switch to one.",
        BrowserToolName::TakeScreenshot => "Capture the visible part of the tab.",
        BrowserToolName::Type => "Replace field text and optionally submit.",
    };
    let mut definition = json!({"description":description});
    if tool == BrowserToolName::HandleDialog {
        definition["inputSchema"] = json!({
            "properties": {
                "accept":{"type":"boolean","description":"True chooses OK. False chooses Cancel."},
                "promptText":{"type":"string","description":"Text to enter before accepting a prompt."}
            },
            "required":["accept"]
        });
    }
    ServerTool::definition(tool.name(), &definition)
}

/// A Codex agent at work, which has Linear, hasn't been given Brilliant yet, and still has Runbooks, which the hub has
/// since removed.
pub(in super::super) fn chat_servers_turn_ends() -> TestHub {
    let runbooks = with_tools("Runbooks", Some("runbooks"), 2);
    let hub = codex_given(vec![with_tools("Linear", Some("linear"), 14), runbooks]);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.status = SessionStatus::Running);
    hub
}

/// The same, with its turn over and a command still running in the background.
pub(in super::super) fn chat_servers_background() -> TestHub {
    let hub = codex_given(vec![with_tools("Linear", Some("linear"), 14)]);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        session.status = SessionStatus::Background;
        session.background_tasks = vec![AgentTask::new("task-1", TaskKind::Command)];
    });
    hub
}

fn codex_hub() -> TestHub {
    TestHub::builder().agents(agents::descriptions()).build()
}

fn codex_given(mut said_of: Vec<ToolServerState>) -> TestHub {
    let hub = codex_hub();
    context_in(&hub);
    hub.tool_servers().add(&named("Linear", tool_server("linear")));
    hub.tool_servers().add(&named("Brilliant", tool_server("brilliant")));
    said_of.push(with_tools("browser", None, 3));
    on_codex(&hub);
    let chat = hub.last_session_id().unwrap();
    hub.observe(observed::tool_servers(chat, said_of));
    hub
}

pub(super) fn on_codex(hub: &TestHub) {
    hub.offer_models(AgentKind::Codex, &models());
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Codex;
        session.agent_capabilities = running(AgentKind::Codex);
        session.model = ModelName::named("gpt-6.1-sol");
    });
}

pub(in super::super) fn chat_servers_to_sign_in_to() -> TestHub {
    let linear = named("Linear", tool_server_needing_sign_in("linear"));
    let said_of = vec![
        said("Linear", Some("linear"), ServerState::Failed),
        with_tools("Notion", Some("notion"), 14),
        said("Runbooks", Some("runbooks"), ServerState::Failed),
    ];
    answer_sign_in(with_servers(linear, said_of), page())
}

pub(in super::super) fn chat_servers_wanting_more_access() -> TestHub {
    let linear = named("Linear", tool_server_wanting_more_access("linear"));
    let said_of = vec![
        with_tools("Linear", Some("linear"), 23),
        with_tools("Notion", Some("notion"), 14),
        with_tools("Runbooks", Some("runbooks"), 2),
    ];
    with_servers(linear, said_of)
}

pub(in super::super) fn chat_servers_edited() -> TestHub {
    let linear = named("Linear", tool_server("linear"));
    let waits = ToolServerState {
        connects_again: Some(ConnectsAgain::WhenItsTurnEnds),
        ..with_tools("Linear", Some("linear"), 23)
    };
    let said_of = vec![waits, with_tools("Notion", Some("notion"), 14), with_tools("Runbooks", Some("runbooks"), 2)];
    let hub = with_servers(linear, said_of);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.status = SessionStatus::Running);
    hub
}

pub(in super::super) fn chat_with_a_server(status: SessionStatus, events: Vec<EventBody>) -> TestHub {
    let hub = chat_world(status, events);
    hub.tool_servers().add(&named("GitHub (Northwind)", tool_server("github")));
    hub
}

fn with_servers(linear: ToolServer, said_of: Vec<ToolServerState>) -> TestHub {
    let hub = TestHub::new();
    with_servers_in(&hub, linear, said_of);
    hub
}

fn with_servers_in(hub: &TestHub, linear: ToolServer, mut said_of: Vec<ToolServerState>) {
    context_in(hub);
    for server in [linear, named("Notion", tool_server("notion")), named("Runbooks", tool_server("runbooks"))] {
        hub.tool_servers().add(&server);
    }
    said_of.extend([said("docs-search", None, ServerState::NeedsSignIn), with_tools("browser", None, 3)]);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.agent_capabilities = running(AgentKind::Claude));
    hub.observe(observed::tool_servers(chat, said_of));
}

pub(super) fn running(agent: AgentKind) -> Option<RunCapabilities> {
    let description = agents::descriptions().into_iter().find(|description| description.kind == agent)?;
    Some(RunCapabilities::new(RunId::new(1), description.capabilities))
}

fn named(name: &str, mut server: ToolServer) -> ToolServer {
    server.name = ToolServerName::stored(name.into());
    match name {
        "Linear" => server.url = ToolServerUrl::stored("https://mcp.linear.app/mcp".into()),
        "Notion" => server.url = ToolServerUrl::stored("https://mcp.notion.com/mcp".into()),
        _ => {}
    }
    server
}

fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
    ToolServerState { hubs: hubs.map(Into::into), ..ToolServerState::new(name.into(), state) }
}

fn with_tools(name: &str, hubs: Option<&str>, tools: u32) -> ToolServerState {
    ToolServerState { tools: Some(tools), ..said(name, hubs, ServerState::Connected) }
}

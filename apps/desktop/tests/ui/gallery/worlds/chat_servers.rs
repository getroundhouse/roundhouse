#![cfg(test)]

use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::fixtures::{observed, tool_server, tool_server_needing_sign_in, tool_server_wanting_more_access};
use protocol::model::{
    AgentKind, ModelName, RunCapabilities, RunId, SessionStatus, ToolServer, ToolServerName, ToolServerUrl,
};
use test_hub::TestHub;

use super::super::codex_screens::models;
use super::scenarios::{chat_world, context_in};
use super::tool_servers::{answer_sign_in, page};

pub(in super::super) fn chat_servers() -> TestHub {
    let linear = named("Linear", tool_server("linear"));
    let runbooks = ToolServerState {
        error: Some("Connection refused".into()),
        ..said("Runbooks", Some("runbooks"), ServerState::Failed)
    };
    let said = vec![with_tools("Linear", Some("linear"), 12), runbooks, with_tools("Notion", Some("notion"), 14)];
    let hub = codex_hub();
    with_servers_in(&hub, linear, said);
    on_codex(&hub);
    hub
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
    let linear = ToolServer {
        url: ToolServerUrl::stored("https://mcp.linear.app/mcp".into()),
        ..named("Linear", tool_server_wanting_more_access("linear"))
    };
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

fn named(name: &str, server: ToolServer) -> ToolServer {
    ToolServer { name: ToolServerName::stored(name.into()), ..server }
}

fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
    ToolServerState {
        name: name.into(),
        hubs: hubs.map(Into::into),
        state,
        error: None,
        tools: None,
        connects_again: None,
    }
}

fn with_tools(name: &str, hubs: Option<&str>, tools: u32) -> ToolServerState {
    ToolServerState { tools: Some(tools), ..said(name, hubs, ServerState::Connected) }
}

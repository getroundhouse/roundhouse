#![cfg(test)]

use client_core::fake_hub::World;
use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::fixtures::{observed, tool_server, tool_server_needing_sign_in, tool_server_wanting_more_access};
use protocol::model::{
    AgentKind, ModelName, RunCapabilities, RunId, SessionStatus, ToolServer, ToolServerName, ToolServerUrl,
};

use super::super::codex_screens::models;
use super::scenarios::{chat_world, context};
use super::tool_servers::page;

pub(in super::super) fn chat_servers() -> World {
    let linear = named("Linear", tool_server("linear"));
    let runbooks = ToolServerState {
        error: Some("Connection refused".into()),
        ..said("Runbooks", Some("runbooks"), ServerState::Failed)
    };
    let said = vec![with_tools("Linear", Some("linear"), 12), runbooks, with_tools("Notion", Some("notion"), 14)];
    let mut world = with_servers(linear, said);
    on_codex(&mut world);
    world
}

/// A Codex agent at work, which has Linear, hasn't been given Brilliant yet, and still has Runbooks, which the hub has
/// since removed.
pub(in super::super) fn chat_servers_turn_ends() -> World {
    let runbooks = with_tools("Runbooks", Some("runbooks"), 2);
    let mut world = codex_given(vec![with_tools("Linear", Some("linear"), 14), runbooks]);
    world.sessions.last_mut().unwrap().status = SessionStatus::Running;
    world
}

/// The same, with its turn over and a command still running in the background.
pub(in super::super) fn chat_servers_background() -> World {
    let mut world = codex_given(vec![with_tools("Linear", Some("linear"), 14)]);
    let chat = world.sessions.last_mut().unwrap();
    chat.status = SessionStatus::Background;
    chat.background_tasks = vec![AgentTask::new("task-1", TaskKind::Command)];
    world
}

fn codex_given(mut said_of: Vec<ToolServerState>) -> World {
    let mut world = context();
    world.tool_servers = vec![named("Linear", tool_server("linear")), named("Brilliant", tool_server("brilliant"))];
    said_of.push(with_tools("browser", None, 3));
    on_codex(&mut world);
    let chat = world.sessions.last().unwrap().id.clone();
    world.observe(observed::tool_servers(chat, said_of));
    world
}

fn on_codex(world: &mut World) {
    world.agents = Some(agents::descriptions());
    world.offer_models(AgentKind::Codex, &models());
    let chat = world.sessions.last_mut().unwrap();
    chat.agent = AgentKind::Codex;
    chat.agent_capabilities = running(AgentKind::Codex);
    chat.model = ModelName::named("gpt-6.1-sol");
}

pub(in super::super) fn chat_servers_to_sign_in_to() -> World {
    let linear = named("Linear", tool_server_needing_sign_in("linear"));
    let said_of = vec![
        said("Linear", Some("linear"), ServerState::Failed),
        with_tools("Notion", Some("notion"), 14),
        said("Runbooks", Some("runbooks"), ServerState::Failed),
    ];
    let mut world = with_servers(linear, said_of);
    world.tool_sign_in_answer = Some(Ok(page()));
    world
}

pub(in super::super) fn chat_servers_wanting_more_access() -> World {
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

pub(in super::super) fn chat_servers_edited() -> World {
    let linear = named("Linear", tool_server("linear"));
    let waits = ToolServerState {
        connects_again: Some(ConnectsAgain::WhenItsTurnEnds),
        ..with_tools("Linear", Some("linear"), 23)
    };
    let said_of = vec![waits, with_tools("Notion", Some("notion"), 14), with_tools("Runbooks", Some("runbooks"), 2)];
    let mut world = with_servers(linear, said_of);
    world.sessions.last_mut().unwrap().status = SessionStatus::Running;
    world
}

pub(in super::super) fn chat_with_a_server(status: SessionStatus, events: Vec<EventBody>) -> World {
    let mut world = chat_world(status, events);
    world.tool_servers.push(named("GitHub (Northwind)", tool_server("github")));
    world
}

fn with_servers(linear: ToolServer, mut said_of: Vec<ToolServerState>) -> World {
    let mut world = context();
    world.tool_servers =
        vec![linear, named("Notion", tool_server("notion")), named("Runbooks", tool_server("runbooks"))];
    said_of.extend([said("docs-search", None, ServerState::NeedsSignIn), with_tools("browser", None, 3)]);
    let chat = world.sessions.last_mut().unwrap();
    chat.agent_capabilities = running(AgentKind::Claude);
    let chat = chat.id.clone();
    world.observe(observed::tool_servers(chat, said_of));
    world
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

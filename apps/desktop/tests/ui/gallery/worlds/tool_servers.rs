use protocol::client::tool_server_checks::{NoToolList, ToolServerUnreached};
use protocol::client::tool_server_saves::ToolServerSaved;
use protocol::client::tool_sign_ins::{NoToolSignIn, ToolSignInBegun, ToolSignInPage};
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::tool_server;
use protocol::model::{ToolServer, ToolServerAuth, ToolServerName, ToolServerUrl, ToolSignInStatus};

use super::conversation;
use client_core::fake_hub::{ToolServerSaveWorld, World};

pub(in crate::gallery) fn tool_servers() -> World {
    let mut world = conversation();
    let docs = ToolServer { auth: ToolServerAuth::Neither, ..server("Docs", "https://docs.northwind.example/mcp") };
    let needs_sign_in = ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn };
    world.tool_servers = vec![
        docs,
        ToolServer { auth: needs_sign_in, ..linear() },
        ToolServer { auth: linear().auth, ..server("Linear (Northwind)", linear().url.as_str()) },
        server("Runbooks", "https://mcp.northwind.example/mcp"),
    ];
    world
}

pub(in crate::gallery) fn one_tool_server() -> World {
    let mut world = conversation();
    world.tool_servers = vec![linear()];
    world
}

pub(in crate::gallery) fn tool_servers_to_edit() -> World {
    let mut world = conversation();
    let metrics = server("Metrics", "https://mcp.metrics.example/v1/mcp?toolsets=core");
    world.tool_servers =
        vec![ToolServer { auth: linear().auth, ..metrics }, server("Runbooks", "https://mcp.northwind.example/mcp")];
    world
}

pub(in crate::gallery) fn tool_server_refused() -> World {
    let mut world = one_tool_server();
    let why = format!("another MCP server is called {}", linear().name);
    world.tool_server_save = ToolServerSaveWorld::Answers(Err(ApiError::new(ErrorCode::Conflict, why)));
    world
}

pub(in crate::gallery) fn tool_server_asked() -> World {
    let mut world = one_tool_server();
    world.tool_server_save = ToolServerSaveWorld::Asking;
    world
}

pub(in crate::gallery) fn tool_server_key_refused() -> World {
    not_listed(one_tool_server(), NoToolList::KeyRefused { status: 401 })
}

pub(in crate::gallery) fn tool_server_unreached() -> World {
    let mut world = tool_servers_to_edit();
    world.tool_servers.retain(|server| matches!(server.auth, ToolServerAuth::Key { .. }));
    not_listed(world, NoToolList::Unreached { why: Some(ToolServerUnreached::ConnectionRefused) })
}

fn not_listed(mut world: World, why: NoToolList) -> World {
    world.tool_server_save = ToolServerSaveWorld::Answers(Ok(ToolServerSaved::NotListed { why }));
    world
}

pub(super) fn page() -> ToolSignInBegun {
    ToolSignInBegun::Page { page: ToolSignInPage::new("https://auth.notion.example/authorize?state=made-up") }
}

pub(in crate::gallery) fn tool_sign_in_waiting() -> World {
    let mut world = one_tool_server();
    world.tool_sign_in_answer = Some(Ok(page()));
    world
}

pub(in crate::gallery) fn no_tool_sign_in() -> World {
    let begun = ToolSignInBegun::NoWay { why: NoToolSignIn::NoAuthorizationServer };
    let mut world = one_tool_server();
    world.tool_sign_in_answer = Some(Ok(begun));
    world
}

pub(in crate::gallery) fn open_tool_server() -> World {
    let mut world = one_tool_server();
    world.tool_sign_in_answer = Some(Ok(ToolSignInBegun::NoSignIn));
    world
}

pub(in crate::gallery) fn tool_sign_in_refused() -> World {
    let why = ApiError::new(ErrorCode::Unavailable, "mcp.linear.app didn't answer in time");
    let mut world = tool_servers();
    world.tool_sign_in_answer = Some(Err(why));
    world
}

fn linear() -> ToolServer {
    let works = ToolServerAuth::SignIn { status: ToolSignInStatus::Works };
    ToolServer { auth: works, ..server("Linear", "https://mcp.linear.app/mcp") }
}

fn server(name: &str, url: &str) -> ToolServer {
    let id = name.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "");
    ToolServer {
        name: ToolServerName::stored(name.to_owned()),
        url: ToolServerUrl::stored(url.to_owned()),
        ..tool_server(&id)
    }
}

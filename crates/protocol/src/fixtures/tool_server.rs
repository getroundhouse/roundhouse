use super::{project, session, workspace};
use crate::model::{
    Project, Records, Rev, ToolServer, ToolServerAuth, ToolServerHeader, ToolServerName, ToolServerUrl,
    ToolSignInStatus,
};

#[expect(clippy::unwrap_used, reason = "Authorization is a header a key can be sent in")]
pub fn tool_server(id: &str) -> ToolServer {
    let header = ToolServerHeader::typed("Authorization").unwrap();
    ToolServer {
        id: id.into(),
        name: ToolServerName::stored(format!("Docs {id}")),
        url: ToolServerUrl::stored(format!("https://{id}.example.com/mcp")),
        auth: ToolServerAuth::Key { header },
        rev: Rev::default(),
    }
}

/// What a hub with `tool_servers` lists, with the chat `s` in the workspace `w` of the project `r`, as [`session`],
/// [`workspace`] and [`project`] make them, since a chat has the servers its project has. The project has each of them.
pub fn chat_with_tool_servers(tool_servers: Vec<ToolServer>) -> Records {
    let ids = tool_servers.iter().map(|server| server.id.clone()).collect();
    Records {
        projects: vec![Project { tool_servers: Some(ids), ..project("r") }],
        workspaces: vec![workspace("w")],
        sessions: vec![session("s")],
        tool_servers,
        ..Records::default()
    }
}

pub fn tool_server_needing_sign_in(id: &str) -> ToolServer {
    signed_in_to(id, ToolSignInStatus::NeedsSignIn)
}

pub fn tool_server_wanting_more_access(id: &str) -> ToolServer {
    signed_in_to(id, ToolSignInStatus::NeedsMoreAccess)
}

fn signed_in_to(id: &str, status: ToolSignInStatus) -> ToolServer {
    ToolServer { auth: ToolServerAuth::SignIn { status }, ..tool_server(id) }
}

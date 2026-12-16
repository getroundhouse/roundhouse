use protocol::capability::setup::{ServerIcon, ServerState, ToolServerState};
use protocol::client::tool_server_checks::{NoToolList, ToolServerUnreached};
use protocol::client::tool_server_saves::ToolServerSaved;
use protocol::client::tool_sign_ins::{NoToolSignIn, ToolSignInBegun, ToolSignInPage};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode};
use protocol::fixtures::tool_server;
use protocol::model::{ToolServer, ToolServerAuth, ToolServerName, ToolServerUrl, ToolSignInStatus};
use test_hub::TestHub;

use super::conversation;

pub(in crate::gallery) fn tool_servers() -> TestHub {
    let hub = conversation();
    let project = "repo-1".into();
    let other = "repo-2".into();
    let neither = |name, url| ToolServer { auth: ToolServerAuth::Neither, ..server(name, url) };
    let docs = neither("Runbooks", "https://docs.example.com/mcp");
    let mut runbooks = ToolServerState::new("Runbooks".into(), ServerState::Connected);
    runbooks.hubs = Some(docs.id.clone());
    runbooks.icons = [ServerIcon { src: BOOK.into(), theme: Some("dark".into()), sizes: vec!["any".into()] }].into();
    for server in [
        docs,
        linear(),
        ToolServer {
            auth: ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn },
            ..server("Notion", "https://mcp.notion.com/mcp")
        },
        server("Sentry", "https://mcp.sentry.dev/mcp"),
        neither("Site search", "https://search.example.com/mcp"),
    ] {
        hub.tool_servers().add_to(&server, &project);
    }
    let figma = ToolServer { auth: linear().auth, ..server("Design files", "https://mcp.figma.com/mcp") };
    let second = ToolServer { id: "other".into(), ..server("Linear", linear().url.as_str()) };
    hub.tool_servers().add_to(&figma, &other);
    hub.tool_servers().add_to(&second, &other);
    hub.observe(protocol::fixtures::observed::tool_servers(hub.last_session_id().unwrap(), vec![runbooks]));
    hub
}

pub(in crate::gallery) fn older_tool_servers() -> TestHub {
    let hub = one_tool_server();
    hub.wire().before_project_server_settings();
    hub
}

pub(in crate::gallery) fn one_tool_server() -> TestHub {
    let hub = conversation();
    hub.tool_servers().add(&linear());
    hub
}

pub(in crate::gallery) fn tool_servers_to_edit() -> TestHub {
    let hub = conversation();
    let metrics = server("Metrics", "https://mcp.metrics.example/v1/mcp?toolsets=core");
    hub.tool_servers().add(&ToolServer { auth: linear().auth, ..metrics });
    hub.tool_servers().add(&server("Runbooks", "https://mcp.northwind.example/mcp"));
    hub
}

pub(in crate::gallery) fn tool_server_refused() -> TestHub {
    one_tool_server()
}

pub(in crate::gallery) fn tool_server_asked() -> TestHub {
    let hub = one_tool_server();
    hub.wire().hold_forever(|req| matches!(req, ClientRequest::ToolServerSave(_)));
    hub
}

pub(in crate::gallery) fn tool_server_key_refused() -> TestHub {
    not_listed(one_tool_server(), NoToolList::KeyRefused { status: 401 })
}

pub(in crate::gallery) fn tool_server_unreached() -> TestHub {
    let hub = conversation();
    hub.tool_servers().add(&server("Runbooks", "https://mcp.northwind.example/mcp"));
    not_listed(hub, NoToolList::Unreached { why: Some(ToolServerUnreached::ConnectionRefused) })
}

/// The approved spec PNGs show `https://*.example` URLs in the form field, so the wire answers the save directly.
fn not_listed(hub: TestHub, why: NoToolList) -> TestHub {
    hub.wire().respond(
        |req| matches!(req, ClientRequest::ToolServerSave(_)),
        move |_| Ok(ClientResponse::ToolServerSaved(ToolServerSaved::NotListed { why })),
    );
    hub
}

pub(super) fn page() -> ToolSignInBegun {
    ToolSignInBegun::Page { page: ToolSignInPage::new("https://auth.notion.example/authorize?state=made-up") }
}

/// The approved spec PNGs show `https://*.example` URLs in the form field, so the wire answers the sign-in start.
pub(super) fn answer_sign_in(hub: TestHub, begun: ToolSignInBegun) -> TestHub {
    hub.wire().respond(
        |req| matches!(req, ClientRequest::ToolSignInStart(_)),
        move |_| Ok(ClientResponse::ToolSignInBegun(begun.clone())),
    );
    hub
}

pub(in crate::gallery) fn tool_sign_in_waiting() -> TestHub {
    answer_sign_in(one_tool_server(), page())
}

pub(in crate::gallery) fn no_tool_sign_in() -> TestHub {
    answer_sign_in(one_tool_server(), ToolSignInBegun::NoWay { why: NoToolSignIn::NoAuthorizationServer })
}

pub(in crate::gallery) fn open_tool_server() -> TestHub {
    answer_sign_in(one_tool_server(), ToolSignInBegun::NoSignIn)
}

pub(in crate::gallery) fn tool_sign_in_refused() -> TestHub {
    let hub = conversation();
    let docs = ToolServer { auth: ToolServerAuth::Neither, ..server("Docs", "https://docs.northwind.example/mcp") };
    let needs_sign_in = ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn };
    for server in [
        docs,
        ToolServer { auth: needs_sign_in, ..linear() },
        ToolServer { auth: linear().auth, ..server("Linear (Northwind)", linear().url.as_str()) },
        server("Runbooks", "https://mcp.northwind.example/mcp"),
    ] {
        hub.tool_servers().add(&server);
    }
    hub.wire().refuse(
        |req| matches!(req, ClientRequest::ToolSignInStart(_)),
        ApiError::new(ErrorCode::Unavailable, "mcp.linear.app didn't answer in time"),
    );
    hub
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

const BOOK: &str = r##"data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
    <rect x="4" y="1" width="24" height="30" rx="5" fill="#57C6B6"/>
    <path d="M10 1v30" stroke="#154542" stroke-width="2"/>
    <path d="M15 2h7v14l-3.5-3L15 16z" fill="#EFFFFB"/>
</svg>"##;

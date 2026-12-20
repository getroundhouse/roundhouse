use protocol::capability::Report;
use protocol::capability::setup::{
    BuiltInServer, ListsTools, ServerIcon, ServerState, ServerTool, ToolInput, ToolServerState,
};
use protocol::model::{ToolScopes, ToolServerName, ToolServerUrl};
use protocol::worker::{
    Ask as _, AskForToolAccess, AskReply, ProxiedServer, RenewToolServer, ServerHeader, ServerSignIn, TokenNumber,
    ToolAccess, WorkerAsk,
};

use super::keeps_its_form;

const SERVER: &str = r#""id":"t","name":"Docs","label":"Docs","url":"https://mcp.example.com/mcp""#;

#[test]
fn catalogs_keep_their_form_whether_they_arrive_with_the_servers_or_afterwards() {
    let tool = ServerTool {
        name: "navigate".into(),
        description: Some("Open a page.".into()),
        inputs: vec![ToolInput { name: "url".into(), kind: Some("string".into()), required: true, description: None }],
    };
    let icon = ServerIcon { src: "data:image/png;base64,iVBORw==".into(), theme: Some("dark".into()), sizes: vec![] };
    let servers = vec![ToolServerState {
        tools: Some(1),
        built_in: Some(BuiltInServer::Browser),
        catalog: [tool].into(),
        icons: [icon].into(),
        ..ToolServerState::new("browser".into(), ServerState::Connected)
    }];
    let payload = concat!(
        r#""servers":[{"name":"browser","state":"connected","tools":1,"built_in":"browser","#,
        r#""catalog":[{"name":"navigate","description":"Open a page.","inputs":[{"name":"url","#,
        r#""kind":"string","required":true}]}],"icons":[{"src":"data:image/png;base64,iVBORw==","theme":"dark"}]}]"#
    );
    let whole = Report::ToolServers { servers: servers.clone() };
    let details = Report::ToolServerDetails { servers };

    keeps_its_form(&whole, &format!(r#"{{"report":"tool_servers",{payload}}}"#));
    keeps_its_form(&details, &format!(r#"{{"report":"tool_server_details",{payload}}}"#));
    assert_eq!(whole.needs(), details.needs());
    assert_eq!(whole.keeper(), details.keeper());
}

#[test]
fn a_connected_server_says_when_to_expect_its_tools_only_where_known() {
    let mut server = ToolServerState::new("docs".into(), ServerState::Connected);
    keeps_its_form(&server, r#"{"name":"docs","state":"connected"}"#);
    server.lists_tools = Some(ListsTools::NextTurn);
    keeps_its_form(&server, r#"{"name":"docs","state":"connected","lists_tools":"next_turn"}"#);

    let newer = r#"{"name":"docs","state":"connected","lists_tools":"made_up"}"#;
    let read: ToolServerState = serde_json::from_str(newer).unwrap();
    assert_eq!(read.lists_tools, Some(ListsTools::Unknown));
}

fn server(header: Option<ServerHeader>, sign_in: Option<ServerSignIn>) -> ProxiedServer {
    ProxiedServer {
        id: "t".into(),
        name: "Docs".into(),
        label: ToolServerName::typed("Docs").unwrap(),
        url: ToolServerUrl::typed("https://mcp.example.com/mcp").unwrap(),
        header,
        sign_in,
    }
}

#[test]
fn a_server_keeps_its_form_signed_in_to_or_not() {
    let works = ServerSignIn::Works { token: TokenNumber::FIRST.next() };
    let header = r#""header":{"name":"Authorization","value":"Bearer made-up"}"#;

    keeps_its_form(&server(None, None), &format!("{{{SERVER}}}"));
    keeps_its_form(
        &server(Some(ServerHeader::bearer("made-up")), Some(works)),
        &format!(r#"{{{SERVER},{header},"sign_in":{{"status":"works","token":2}}}}"#),
    );
    keeps_its_form(
        &server(None, Some(ServerSignIn::NeedsSignIn)),
        &format!(r#"{{{SERVER},"sign_in":{{"status":"needs_sign_in"}}}}"#),
    );
}

#[test]
fn a_server_whose_sign_in_stands_as_only_a_newer_hub_knows_reads_with_the_rest() {
    let newer = format!(r#"{{{SERVER},"sign_in":{{"status":"made_up","with":1}}}}"#);

    let read: ProxiedServer = serde_json::from_str(&newer).unwrap();

    assert_eq!(read, server(None, Some(ServerSignIn::Unknown)));
}

#[test]
fn asking_for_another_access_token_keeps_its_form_and_so_does_its_answer() {
    let asked = RenewToolServer { server: "t".into(), refused: TokenNumber::FIRST };

    keeps_its_form(&asked.into_ask(), r#"{"method":"renew_tool_server","server":"t","refused":1}"#);
    let newer = r#"{"method":"renew_tool_server","server":"t","refused":1,"newer":2}"#;
    assert!(matches!(serde_json::from_str(newer).unwrap(), WorkerAsk::RenewToolServer(_)));
    let answer = AskReply::ToolServer(server(None, Some(ServerSignIn::NeedsSignIn)));
    keeps_its_form(&answer, &format!(r#"{{"result":"tool_server",{SERVER},"sign_in":{{"status":"needs_sign_in"}}}}"#));
}

#[test]
fn asking_for_more_access_keeps_its_form_and_so_does_each_answer() {
    let wants = ToolScopes::of(["read", "write"]);
    let asked = AskForToolAccess { server: "t".into(), refused: TokenNumber::FIRST, wants };
    let newer = r#"{"result":"tool_access","kind":"made_up","made_up":1}"#;

    let ask = r#"{"method":"ask_for_tool_access","server":"t","refused":1,"wants":"read write"}"#;
    keeps_its_form(&asked.into_ask(), ask);
    for (answer, kind) in [
        (ToolAccess::SignInAgain, "sign_in_again"),
        (ToolAccess::NotAskedFor, "not_asked_for"),
        (ToolAccess::OtherToken, "other_token"),
    ] {
        keeps_its_form(&AskReply::ToolAccess(answer), &format!(r#"{{"result":"tool_access","kind":"{kind}"}}"#));
    }
    assert_eq!(serde_json::from_str::<AskReply>(newer).unwrap(), AskReply::ToolAccess(ToolAccess::Unknown));
}

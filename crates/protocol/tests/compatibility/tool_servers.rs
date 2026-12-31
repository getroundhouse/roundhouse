use protocol::capability::Report;
use protocol::capability::setup::{
    BuiltInServer, ListsTools, ServerIcon, ServerState, ServerTool, ToolInput, ToolServerState,
};

use super::keeps_its_form;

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

#[test]
fn a_worker_or_hub_without_the_builtin_catalog_can_still_exchange_tool_servers() {
    use protocol::worker::catalog::ToolCatalog;
    use protocol::worker::{ProxiedServer, ToolServersSet};

    #[rrpc::message]
    struct Previous {
        #[n(1)]
        servers: Vec<ProxiedServer>,
    }

    let bytes = rrpc::encode(Previous { servers: vec![] }).unwrap();
    let set: ToolServersSet = rrpc::decode(&bytes).unwrap();
    assert_eq!(set.roundhouse, None);
    let catalog = ToolCatalog { tools: [1; 20], with_questions: [2; 20] };
    let current = ToolServersSet { roundhouse: Some(catalog), ..set };
    let bytes = rrpc::encode(&current).unwrap();
    assert_eq!(rrpc::decode(&bytes), Ok(current));
    assert!(rrpc::decode::<Previous>(&bytes).unwrap().servers.is_empty());
}

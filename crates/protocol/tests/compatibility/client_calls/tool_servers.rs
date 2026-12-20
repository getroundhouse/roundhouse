use protocol::client::tool_servers::{ToolServerAdd, ToolServerEdit, ToolServerRemove};
use protocol::client::{ClientRequest, ClientResponse, HubNotice};
use protocol::frame;
use protocol::model::{
    Project, RecordKey, Records, Rev, ToolServer, ToolServerAuth, ToolServerAuthEdit, ToolServerAuthGiven,
    ToolServerKey, ToolServerName, ToolServerUrl,
};

use super::{answered, asked};

const WITH_KEY: &str = concat!(
    r#""id":"t","name":"Linear (Northwind)","url":"https://mcp.example.com/mcp","#,
    r#""auth":{"kind":"key","header":"Authorization"},"rev":3"#,
);

fn with_key() -> ToolServer {
    ToolServer {
        name: ToolServerName::typed("Linear (Northwind)").unwrap(),
        url: ToolServerUrl::typed("https://mcp.example.com/mcp").unwrap(),
        rev: Rev::new(3),
        ..protocol::fixtures::tool_server("t")
    }
}

#[test]
fn every_request_about_a_tool_server_keeps_its_form() {
    let add = |auth| ToolServerAdd {
        id: "t".into(),
        name: "Linear (Northwind)".to_string(),
        url: "https://mcp.example.com/mcp".to_string(),
        auth,
    };
    let key = ToolServerAuthGiven::Key { header: "Authorization".to_string(), key: ToolServerKey::new("made-up") };

    asked(
        ClientRequest::ToolServerAdd(add(key)),
        r#"{"method":"tool_server_add","id":"t","name":"Linear (Northwind)","url":"https://mcp.example.com/mcp","auth":{"kind":"key","header":"Authorization","key":"made-up"}}"#,
    );
    asked(
        ClientRequest::ToolServerAdd(add(ToolServerAuthGiven::Neither)),
        r#"{"method":"tool_server_add","id":"t","name":"Linear (Northwind)","url":"https://mcp.example.com/mcp","auth":{"kind":"neither"}}"#,
    );
    asked(
        ClientRequest::ToolServerRemove(ToolServerRemove { id: "t".into() }),
        r#"{"method":"tool_server_remove","id":"t"}"#,
    );
}

/// A hub from before projects listed theirs says nothing, which reads as every server the hub has.
#[test]
fn a_projects_record_lists_its_tool_servers_once_each_in_the_order_of_their_ids() {
    let listing = |servers: &[&str]| Project {
        github_account: None,
        tool_servers: Some(servers.iter().map(|id| (*id).into()).collect()),
        ..protocol::fixtures::project("r")
    };
    let said = |servers: &str| {
        format!(
            r#"{{"result":"repo","id":"r","name":"r","origin":{{"kind":"checkout","path":"/r"}},"link":{{"state":"no_address"}},"created_at_ms":0{servers},"rev":0}}"#
        )
    };

    answered(ClientResponse::Repo(listing(&["t-2", "t-1", "t-2"])), &said(r#","tool_servers":["t-1","t-2"]"#));
    answered(ClientResponse::Repo(listing(&[])), &said(r#","tool_servers":[]"#));
    answered(ClientResponse::Repo(protocol::fixtures::project("r")), &said(""));

    let (older, theirs) = (protocol::fixtures::project("r"), listing(&["t-1"]));
    assert!(older.has_tool_server(&"t-1".into()) && older.has_tool_server(&"t-2".into()));
    assert!(theirs.has_tool_server(&"t-1".into()) && !theirs.has_tool_server(&"t-2".into()));
}

#[test]
fn an_edit_of_a_tool_server_holds_only_what_changes_and_keeps_its_form() {
    let edit = |name: Option<&str>, url: Option<&str>, auth| {
        let (name, url) = (name.map(str::to_string), url.map(str::to_string));
        ToolServerEdit { id: "t".into(), name, url, auth, saved_anyway: false }
    };
    let asked = |edit, line: &str| asked(ClientRequest::ToolServerEdit(edit), line);
    let key = |key: Option<&str>| ToolServerAuthEdit::Key {
        header: "X-Key".to_string(),
        key: key.map(ToolServerKey::new),
        url: "https://mcp.example.com/mcp".to_string(),
    };
    let of = |rest: &str| format!(r#"{{"method":"tool_server_edit","id":"t"{rest}}}"#);

    asked(edit(None, None, None), &of(""));
    asked(edit(Some("Sentry"), None, None), &of(r#","name":"Sentry""#));
    asked(edit(None, Some("https://mcp.example.com"), None), &of(r#","url":"https://mcp.example.com""#));
    asked(edit(None, None, Some(ToolServerAuthEdit::Neither)), &of(r#","auth":{"kind":"neither"}"#));
    asked(
        edit(None, None, Some(key(Some("made-up")))),
        &of(r#","auth":{"kind":"key","header":"X-Key","key":"made-up","url":"https://mcp.example.com/mcp"}"#),
    );
    asked(
        edit(None, None, Some(key(None))),
        &of(r#","auth":{"kind":"key","header":"X-Key","url":"https://mcp.example.com/mcp"}"#),
    );
    // Left out where it wasn't, as an older client's edit, which says nothing of it, reads.
    let anyway = ToolServerEdit { saved_anyway: true, ..edit(Some("Sentry"), None, None) };
    asked(anyway, &of(r#","name":"Sentry","saved_anyway":true"#));
}

#[test]
fn a_tool_servers_record_keeps_its_form_as_a_reply() {
    let neither = ToolServer { auth: ToolServerAuth::Neither, ..with_key() };

    answered(ClientResponse::ToolServer(with_key()), &format!(r#"{{"result":"tool_server",{WITH_KEY}}}"#));
    answered(
        ClientResponse::ToolServer(neither),
        r#"{"result":"tool_server","id":"t","name":"Linear (Northwind)","url":"https://mcp.example.com/mcp","auth":{"kind":"neither"},"rev":3}"#,
    );
}

#[test]
fn a_notice_of_a_tool_server_reads_as_its_record_and_its_removal_by_its_key_and_a_list_holds_it() {
    let line = format!(r#"{{"notice":"tool_server",{WITH_KEY}}}"#);
    let removed = r#"{"notice":"removed","record":{"kind":"tool_server","id":"t"},"rev":4}"#;
    let list = Records { tool_servers: vec![with_key()], ..Records::default() };

    let notice = frame::decode::<HubNotice>(line.as_bytes()).unwrap();
    let removal = frame::decode::<HubNotice>(removed.as_bytes()).unwrap();
    let listed = serde_json::to_string(&list).unwrap();

    assert_eq!(notice, HubNotice::ToolServer(with_key()));
    assert_eq!(removal, HubNotice::Removed { record: RecordKey::ToolServer { id: "t".into() }, rev: Rev::new(4) });
    assert!(listed.contains(&format!(r#""tool_servers":[{{{WITH_KEY}}}]"#)), "{listed}");
    assert_eq!(serde_json::from_str::<Records>(&listed).unwrap(), list);
}

#[test]
fn a_way_of_knowing_the_person_this_build_doesnt_know_reads_as_unknown() {
    let auth = r#"{"kind":"passkey","made_up":1}"#;

    assert_eq!(serde_json::from_str::<ToolServerAuth>(auth).unwrap(), ToolServerAuth::Unknown);
    assert_eq!(serde_json::from_str::<ToolServerAuthGiven>(auth).unwrap(), ToolServerAuthGiven::Unknown);
    assert_eq!(serde_json::from_str::<ToolServerAuthEdit>(auth).unwrap(), ToolServerAuthEdit::Unknown);
}

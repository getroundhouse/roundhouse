//! Checking a tool server as it's added and edited, as a client from before saves has the hub do.

#![cfg(test)]

use std::path::PathBuf;

use protocol::client::project_tool_servers::ProjectToolServerAdd;
use protocol::client::tool_server_checks::{NoToolList, ToolServerCheck, ToolServerChecked, ToolServerToCheck};
use protocol::client::tool_servers::{ToolServerAdd, ToolServerEdit};
use protocol::model::{ToolServerAuthEdit, ToolServerAuthGiven, ToolServerKey};

use crate::support::{TestDaemon, calls};
use crate::tool_servers::{ANOTHER, CALL, KEY, add, holding, stand_in};

const WRONG: &str = "made-up-wrong-key-of-a-person";
const REFUSED: ToolServerChecked = ToolServerChecked::NotListed { why: NoToolList::KeyRefused { status: 401 } };
const LISTED: ToolServerChecked = ToolServerChecked::Listed { tools: 1 };

#[test]
fn a_server_is_asked_with_the_key_its_to_have_and_whats_checked_is_neither_kept_nor_added() {
    let (url, heard) = stand_in();
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let to_add = |key: &str| {
        let auth = ToolServerAuthGiven::Key { header: "X-Key".into(), key: ToolServerKey::new(key) };
        let add = ToolServerAdd { id: "t".into(), name: "Linear".into(), url: url.clone(), auth };
        ToolServerToCheck::AddToProject(ProjectToolServerAdd { project: workspace.project_id.clone(), add })
    };
    let to_edit = |key: Option<&str>| {
        let key = key.map(ToolServerKey::new);
        let auth = ToolServerAuthEdit::Key { header: "X-Key".into(), key, url: url.clone() };
        let queried = Some(format!("{url}?tools=a"));
        ToolServerToCheck::Edit(ToolServerEdit {
            id: "t".into(),
            name: None,
            url: queried,
            auth: Some(auth),
            saved_anyway: false,
        })
    };

    assert_eq!(client.call(ToolServerCheck { of: to_add(WRONG) }).unwrap(), REFUSED);
    assert_eq!(client.call(ToolServerCheck { of: to_add(KEY) }).unwrap(), LISTED);

    assert!(heard.try_iter().all(|took| took.key == KEY));
    assert_eq!(client.records().unwrap().tool_servers, []);
    assert_eq!(holding(&daemon.path(""), KEY), Vec::<PathBuf>::new());

    add(&client, workspace.project_id, url.clone());
    assert_eq!(client.call(ToolServerCheck { of: to_edit(Some(WRONG)) }).unwrap(), REFUSED);
    assert_eq!(client.call(ToolServerCheck { of: to_edit(Some(ANOTHER)) }).unwrap(), LISTED);
    assert!(heard.try_iter().all(|took| took.key == ANOTHER));
    assert_eq!(client.call(ToolServerCheck { of: to_edit(None) }).unwrap(), LISTED, "with the one it keeps");

    assert_eq!(calls::run(&daemon, &client, &chat.id, CALL, 1), [("Found issue 7".to_string(), false)]);
    assert!(heard.try_iter().all(|took| took.key == KEY), "which is what its agents have");
    for checked in [WRONG, ANOTHER] {
        assert_eq!(holding(&daemon.path(""), checked), Vec::<PathBuf>::new());
    }
}

/// Only a separate daemon can have an empty certificate store without changing it for every test in this process.
#[test]
fn without_certificates_the_hub_can_check_an_http_server_and_the_worker_can_call_only_http() {
    let (url, _) = stand_in();
    let daemon = TestDaemon::start_with(vec![
        ("SSL_CERT_FILE", "missing.pem".to_owned()),
        ("SSL_CERT_DIR", "missing-certs".to_owned()),
    ]);
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let of = ToolServerToCheck::AddToProject(ProjectToolServerAdd {
        project: workspace.project_id.clone(),
        add: crate::tool_servers::adding(url.clone()),
    });
    assert_eq!(client.call(ToolServerCheck { of }).unwrap(), LISTED);
    let https = ToolServerAdd {
        id: "secure".into(),
        name: "Secure".into(),
        url: url.replacen("http:", "https:", 1),
        auth: ToolServerAuthGiven::Neither,
    };
    crate::tool_servers::add_to(&client, https, workspace.project_id.clone());
    add(&client, workspace.project_id, url);

    let script = format!("{CALL}; mcp:Secure/find_issue {{}}; {CALL}");
    let replies = calls::run(&daemon, &client, &chat.id, &script, 1);

    let [before, (why, failed), after] = &replies[..] else { panic!("{replies:?}") };
    assert_eq!(before, &("Found issue 7".to_string(), false));
    assert!(*failed && why.contains("certificates couldn't be read"), "{replies:?}");
    assert_eq!(after, before);
}

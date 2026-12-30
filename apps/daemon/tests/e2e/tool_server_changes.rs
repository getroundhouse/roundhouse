#![cfg(test)]

use protocol::capability::setup::ServerState;
use protocol::client::tool_servers::ToolServerRemove;

use crate::support::{Gate, TestDaemon, calls, hub_servers, wait_until};
use crate::tool_servers::{CALL, add, stand_in};

/// Claude takes a changed list mid-turn, so the call after the server is added, in the same turn, reaches it.
#[test]
fn a_running_agent_is_given_a_server_added_mid_turn_and_one_removed_leaves_it() {
    let (url, heard) = stand_in();
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let gate = Gate::new(&daemon, "added");
    calls::hold_before(&daemon, &client, &chat.id, &gate, CALL);

    add(&client, workspace.project_id, url);
    wait_until("it to be connected", || {
        hub_servers(&client, &chat.id).iter().any(|server| server.state == ServerState::Connected)
    });
    gate.open();

    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    assert_eq!(calls::results(&events).last(), Some(&("Found issue 7".to_string(), false)));
    assert!(heard.try_iter().any(|took| took.method == "tools/call"), "the call reached it");

    client.call(ToolServerRemove { id: "t".into() }).unwrap();
    wait_until("it to have gone", || hub_servers(&client, &chat.id).is_empty());
}

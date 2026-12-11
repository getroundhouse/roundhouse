#![cfg(test)]

use client_core::Connection;
use protocol::capability::setup::{ServerState, ToolServerState};
use protocol::client::tool_servers::ToolServerRemove;
use protocol::model::{Observation, Observed, SessionId, SessionStatus};

use crate::support::{TestDaemon, calls, session_records, wait_for_status, wait_for_turn_end, wait_until};
use crate::tool_servers::{CALL, add, stand_in};

/// The hub's servers as the agent in `chat` last said them.
fn hubs(client: &Connection, chat: &SessionId) -> Vec<ToolServerState> {
    let listed = session_records(client, chat).observations.into_iter();
    let servers = listed.filter_map(|observation| match observation {
        Observation::SessionToolServers { servers: Observed::AsOf { value, .. }, .. } => Some(value),
        _ => None,
    });
    servers.flatten().filter(|server| server.hubs.is_some()).collect()
}

/// Claude takes a changed list mid-turn, so the call after the server is added, in the same turn, reaches it.
#[test]
fn a_running_agent_is_given_a_server_added_mid_turn_and_one_removed_leaves_it() {
    let (url, heard) = stand_in();
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let gate = daemon.path("added");
    client.session_prompt(&chat.id, &format!("hang-until:{}; {CALL}", gate.display()), None).unwrap();
    wait_for_status(&client, &chat.id, SessionStatus::Running);

    add(&client, url);
    wait_until("it to be connected", || {
        hubs(&client, &chat.id).iter().any(|server| server.state == ServerState::Connected)
    });
    std::fs::write(gate, "").unwrap();

    let events = wait_for_turn_end(&client, &chat.id, 1);
    assert_eq!(calls::results(&events).last(), Some(&("Found issue 7".to_string(), false)));
    assert!(heard.try_iter().any(|took| took.method == "tools/call"), "the call reached it");

    client.call(ToolServerRemove { id: "t".into() }).unwrap();
    wait_until("it to have gone", || hubs(&client, &chat.id).is_empty());
}

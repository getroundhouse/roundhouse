#![cfg(test)]

use agents_managed::AgentClis;
use client_core::RecordsFeed;
use protocol::client::admin::AgentList;

use crate::support::{TestDaemon, wait_until};

#[test]
fn a_client_copy_holds_each_agents_capabilities_and_managed_version() {
    let daemon = TestDaemon::start();
    let client = daemon.client();

    let feed = RecordsFeed::start(&client);

    wait_until("the copy to have caught up", || feed.connected());
    let snapshot = feed.snapshot();
    let mut listed = client.call(AgentList).unwrap().agents;
    for agent in &mut listed {
        assert_eq!(snapshot.agents().of(agent.kind), Some(&*agent));
        assert_eq!(agent.managed_version.take(), AgentClis::managed_version(agent.kind));
    }
    assert_eq!(listed, agents::descriptions());
}

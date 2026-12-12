#![cfg(test)]

use client_core::RecordsFeed;
use protocol::model::AgentKind;

use crate::support::{TestDaemon, wait_until};

#[test]
fn a_client_copy_holds_what_each_kind_of_agent_offers_as_its_adapter_describes_it() {
    let daemon = TestDaemon::start();
    let client = daemon.client();

    let feed = RecordsFeed::start(&client);

    wait_until("the copy to have caught up", || feed.connected());
    assert_eq!(feed.snapshot().agents().of(AgentKind::Claude), Some(&agents::claude::description()));
    assert_eq!(client.agent_list().unwrap(), agents::descriptions());
}

#![cfg(test)]

use client_core::RecordsFeed;
use protocol::model::{HubSettingsChange, SessionStatus};

use crate::support::{TestDaemon, wait_for_status, wait_until};

pub(crate) fn keep_awake(on: bool) -> HubSettingsChange {
    HubSettingsChange { keep_awake: Some(on), ..HubSettingsChange::default() }
}

#[test]
fn a_change_reaches_every_client_and_outlives_the_hub() {
    let mut daemon = TestDaemon::start();
    let (client, other) = (daemon.client(), daemon.client());
    let following = RecordsFeed::start(&other);
    wait_until("the other client to hear what the hub starts out doing", || {
        following.snapshot().hub_settings().is_some_and(|settings| settings.keep_awake)
    });

    let off = client.hub_configure(keep_awake(false)).unwrap();

    assert!(!off.keep_awake);
    wait_until("the other client to hear", || following.snapshot().hub_settings() == Some(&off));
    assert_eq!(client.hub_configure(HubSettingsChange::default()).unwrap(), off, "changing nothing changes nothing");
    drop((client, other));
    daemon.kill_hub();
    daemon.start_hub();
    assert_eq!(daemon.client().records().unwrap().hub_settings, Some(off));
}

#[test]
fn a_hub_set_not_to_keep_its_machine_awake_doesnt_once_it_starts_again() {
    let mut daemon = TestDaemon::start();
    daemon.client().hub_configure(keep_awake(false)).unwrap();
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);

    client.session_prompt(&session.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);

    // The hub looks at what's at work each time a session's status changes, which it now has.
    assert!(!client.hub_status().unwrap().keeping_awake);
}

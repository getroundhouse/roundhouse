#![cfg(test)]

use client_core::RecordsFeed;
use protocol::client::admin::HubConfigure;
use protocol::client::switches::Switch;
use protocol::model::{HubSettingsChange, SessionStatus};

use crate::support::{TestDaemon, wait_for_status, wait_until};

#[test]
fn a_change_reaches_every_client_and_outlives_the_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let other = local_hub::open_local(&daemon.paths()).unwrap();
    other.hello("test".into()).unwrap();
    let following = RecordsFeed::start(&other);
    wait_until("the other client to hear what the hub starts out doing", || {
        following.snapshot().hub_settings().is_some_and(|settings| settings.keep_awake)
    });

    assert!(client.application_client().is_some());
    let patch = HubConfigure { settings: Switch::KeepAwake.change(false) };
    assert!(client.call(patch).unwrap_err().is_unsupported());
    let (_, revision) = client.set_switch(Switch::KeepAwake, false).unwrap().unwrap();
    wait_until("the other client to hear", || {
        following.snapshot().hub_settings().is_some_and(|s| s.rev == revision && !s.keep_awake)
    });
    let off = other.call(HubConfigure { settings: HubSettingsChange::default() }).unwrap();

    assert_eq!(following.snapshot().hub_settings(), Some(&off));
    assert_eq!(off.rev, revision, "changing nothing changes nothing");
    drop((client, other));
    daemon.kill_hub();
    daemon.start_hub();
    assert_eq!(daemon.client().records().unwrap().hub_settings, Some(off));
}

#[test]
fn a_hub_set_not_to_keep_its_machine_awake_doesnt_once_it_starts_again() {
    let mut daemon = TestDaemon::start();
    daemon.client().set_switch(Switch::KeepAwake, false).unwrap().unwrap();
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);

    client.session_prompt(&session.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);

    // The hub looks at what's at work each time a session's status changes, which it now has.
    assert!(!client.hub_status().unwrap().keeping_awake);
}

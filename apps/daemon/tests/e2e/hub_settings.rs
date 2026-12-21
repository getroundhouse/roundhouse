#![cfg(test)]

use client_core::RecordsFeed;
use protocol::client::switches::{SetOutcome, Switch};
use protocol::model::SessionStatus;

use crate::support::{TestDaemon, wait_for_status, wait_until};

#[test]
fn a_change_reaches_every_client_and_outlives_the_hub() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let other = local_hub::open_local(daemon.runtime(), &daemon.paths()).unwrap();
    other.hello("test".into()).unwrap();
    let following = RecordsFeed::start(&other);
    wait_until("the other client to hear what the hub starts out doing", || {
        following.snapshot().hub_settings().is_some_and(|settings| settings.keep_awake)
    });

    assert!(client.application_client().is_some());
    assert_eq!(client.set_switch(Switch::KeepAwake, false).unwrap(), SetOutcome::Applied);
    wait_until("the other client to hear", || {
        following.snapshot().hub_settings().is_some_and(|settings| !settings.keep_awake)
    });
    let off = following.snapshot().hub_settings().unwrap().clone();
    assert_eq!(client.set_switch(Switch::KeepAwake, false).unwrap(), SetOutcome::Applied);
    drop((client, other));
    daemon.kill_hub();
    daemon.start_hub();
    assert_eq!(daemon.client().records().unwrap().hub_settings, Some(off));
}

#[test]
fn a_hub_set_not_to_keep_its_machine_awake_doesnt_once_it_starts_again() {
    let mut daemon = TestDaemon::start();
    assert_eq!(daemon.client().set_switch(Switch::KeepAwake, false).unwrap(), SetOutcome::Applied);
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);

    client.session_prompt(&session.id, &format!("background:{}", daemon.path("never").display()), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Background);

    // The hub looks at what's at work each time a session's status changes, which it now has.
    assert!(!client.hub_status().unwrap().keeping_awake);
}

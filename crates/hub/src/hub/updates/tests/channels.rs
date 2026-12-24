use fetching::serving::{Reply, serve};
use protocol::client::connection::{Activity, ActivityOutcome, ConnectionClient};
use protocol::client::switches::Switch;
use protocol::client::updates::{Channel, Check, HubUpdatesClient, UpdateOutcome, UpdateRefusal};
use ring::signature::KeyPair as _;
use update_feed::{Sources, UpdateFeedKey};

use super::looking::{release, served, signed, signing_key};
use super::updating::{failed, found_update, start, told, under_way};
use crate::UpdateFeed;
use crate::hub::tests::{hub_in, hub_in_again};

#[tokio::test]
async fn switching_checks_stable_even_while_edge_is_stalled_and_never_installs_an_older_release() {
    let dir = tempfile::tempdir().unwrap();
    let pair = signing_key();
    let (edge, edge_sig) = signed(&pair, &[release("0.1.9", true)]);
    let (stable, stable_sig) = signed(&pair, &[release("0.1.7", true)]);
    let (held, finish) = edge.clone().held_after(1);
    let edge_url = "channels/edge/macos-arm64.json";
    let stable_url = "channels/stable/macos-arm64.json";
    let server = serve(vec![
        (edge_url.into(), vec![edge.clone(), held, edge]),
        (format!("{edge_url}.sig"), vec![edge_sig]),
        (stable_url.into(), vec![stable]),
        (format!("{stable_url}.sig"), vec![stable_sig]),
    ])
    .unwrap();
    let feed = UpdateFeed {
        sources: Sources::new(&server.base),
        key: UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap()),
        target: "macos-arm64",
    };
    let hub = hub_in(dir.path());
    hub.updates.read_from(feed, "0.1.8", dir.path().join("service"));
    hub.carry_out(&hub.store().preferences().unwrap());
    let client = hub.seven_for_test("desktop", tokio::runtime::Handle::current());
    let api = HubUpdatesClient::new(client.clone());
    assert_eq!(ConnectionClient::new(client).set_activity(Activity::Idle).await, Ok(ActivityOutcome::Applied));
    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    assert_eq!(api.check().await, Ok(Ok(())));
    let offered = api.current().snapshot().await.unwrap();
    assert_eq!(offered.channel, Some(Channel::Edge));
    assert_eq!(offered.check.offered(), Some("0.1.9"));
    assert_eq!(offered.attempt, None, "checking never requests an installation");
    let watcher = tokio::spawn(hub.clone().look_for_updates());
    waiting::task::wait("the second Edge check", || server.asked().len() == 3).await;

    assert_eq!(api.set_channel(Channel::Stable).await, Ok(Ok(())));
    hub.update_if_unused();
    let stable = told(&hub, |s| s.ahead == Some(true)).await;
    finish.now();

    assert_eq!(stable.channel, Some(Channel::Stable));
    assert_eq!(stable.check.offered(), None);
    assert_eq!(stable.attempt, None);
    assert_eq!(api.update().await.unwrap(), UpdateOutcome::Current);
    assert_eq!(api.check_and_update().await.unwrap(), UpdateOutcome::Current);
    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    let back = told(&hub, |s| s.check.offered() == Some("0.1.9")).await;
    watcher.abort();
    assert_eq!(back.channel, Some(Channel::Edge));
    assert_eq!(back.ahead, Some(false));
    hub.update_if_unused();
    told(&hub, failed).await;
}

#[tokio::test]
async fn a_switch_forgets_the_old_offer_even_when_the_new_check_fails_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let feed = served(&[release("0.1.9", true)], None);
    hub.updates.read_from(feed.clone(), "0.1.8", dir.path().join("service"));
    assert_eq!(hub.updates.current().channel, Some(Channel::Stable));
    hub.set_test_switch(Switch::AutomaticUpdates, false).await;
    let api = HubUpdatesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    assert_eq!(api.check().await, Ok(Ok(())));
    assert_eq!(hub.updates.current().check.offered(), Some("0.1.9"));

    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    let reset = api.current().snapshot().await.unwrap();
    assert_eq!(reset.check, Check::NotChecked);
    assert_eq!(reset.ahead, None);
    assert!(matches!(api.update().await.unwrap(), UpdateOutcome::Unavailable { .. }));
    assert_eq!(api.check().await, Ok(Ok(())));
    let failed = api.current().snapshot().await.unwrap();
    assert!(matches!(failed.check, Check::Failed { previous: None, .. }));
    let saved = hub.store().preferences().unwrap();
    assert_eq!(saved.settings.auto_update, Some(false));
    assert_eq!(saved.channel, Channel::Edge);
    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    assert_eq!(hub.updates.current(), failed);
    assert_eq!(hub.store().preferences().unwrap(), saved);
    drop(api);
    drop(hub);

    let again = hub_in_again(dir.path());
    again.updates.read_from(feed, "0.1.8", dir.path().join("service"));
    again.carry_out(&again.store().preferences().unwrap());
    let restarted = again.updates.current();
    assert_eq!(restarted.channel, Some(Channel::Edge));
    assert_eq!(restarted.check, Check::NotChecked);
    assert_eq!(again.store().preferences().unwrap().settings.auto_update, Some(false));
}

#[tokio::test]
async fn an_update_already_downloading_keeps_its_target_when_the_channel_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (held, finish) = Reply::file("tampered").held_after(1);
    let (hub, _) = found_update(dir.path(), b"expected", held).await;
    let api = HubUpdatesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    start(&hub).await;

    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    let switched = hub.updates.current();
    assert_eq!(switched.channel, Some(Channel::Edge));
    assert_eq!(switched.check, Check::NotChecked);
    assert_eq!(switched.attempt, Some(under_way()));
    start(&hub).await;
    finish.now();

    let failed = told(&hub, failed).await;
    assert_eq!(failed.channel, Some(Channel::Edge));
    assert_eq!(failed.check.offered(), None);
}

#[tokio::test]
async fn an_unknown_choice_cannot_replace_the_saved_channel() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.updates.read_from(UpdateFeed::unserved(), "0.1.8", dir.path().join("service"));
    let api = HubUpdatesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
    assert_eq!(api.set_channel(Channel::Edge).await, Ok(Ok(())));
    assert_eq!(api.set_channel(Channel::Unknown).await, Ok(Err(UpdateRefusal::UnknownChannel)));
    assert_eq!(api.current().snapshot().await.unwrap().channel, Some(Channel::Edge));
    assert_eq!(hub.store().preferences().unwrap().channel, Channel::Edge);
}

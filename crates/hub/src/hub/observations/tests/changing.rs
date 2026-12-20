use protocol::client::HubNotice;
use protocol::model::{Observation, ObservationKey, Observed};

use super::super::ProviderDeclared;
use super::super::keepers::Keeper;
use super::super::kinds::WorkspaceLines;
use super::seen::{as_of, lines, listed, of_w, told, told_copy};
use crate::hub::tests::hub_in;
use crate::store::now_ms;
use crate::worker_link::WorkerLink;

/// A read that began before the one kept, and lands after it, changes nothing.
#[tokio::test]
async fn only_a_read_that_finds_something_else_tells_clients_and_moves_the_revision() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut feed = hub.subscribe_feed();
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
    let first = told_copy(&mut feed);
    let (before, list_rev) = listed(&hub).await;
    assert_eq!(before, std::slice::from_ref(&first));
    assert_eq!(first, of_w(as_of(lines(3, 1), 1_000), first.rev()));

    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 2_000).await.result().unwrap();

    assert_eq!(told(&mut feed), []);
    assert_eq!(listed(&hub).await, (before, list_rev), "as of the read that found it, at the same revision");

    hub.observation_read::<WorkspaceLines>("w".into(), lines(4, 1), 3_000).await.result().unwrap();
    hub.observation_read::<WorkspaceLines>("w".into(), lines(5, 0), 2_500).await.result().unwrap();

    let changed = told_copy(&mut feed);
    assert!(changed.rev() > list_rev, "{changed:?} after a list at {list_rev}");
    assert_eq!(changed, of_w(as_of(lines(4, 1), 3_000), changed.rev()));
    assert_eq!(listed(&hub).await.0, [changed], "the late read left it");
}

/// Lines are as of when what kept them let go, and another letting go of what it doesn't keep changes nothing.
#[tokio::test]
async fn an_observation_is_current_while_something_keeps_it_and_as_its_kind_says_once_that_lets_go() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
    let mut feed = hub.subscribe_feed();

    hub.observation_kept_by::<WorkspaceLines>("w".into(), Keeper::Hub).await.result().unwrap();

    assert_eq!(told(&mut feed), [], "read before, so not current");

    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 2_000).await.result().unwrap();
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 3_000).await.result().unwrap();

    let current = told_copy(&mut feed);
    assert_eq!(current, of_w(Observed::Current { value: lines(3, 1) }, current.rev()));

    let another = Keeper::Worker(WorkerLink::unconnected().id);
    hub.observation_no_longer_kept_by::<WorkspaceLines>("w".into(), another, now_ms()).await.result().unwrap();
    assert_eq!(told(&mut feed), [], "what another doesn't keep is left as it was");
    let before = now_ms();
    hub.observation_no_longer_kept_by::<WorkspaceLines>("w".into(), Keeper::Hub, now_ms()).await.result().unwrap();

    let let_go = told_copy(&mut feed);
    assert!(let_go.rev() > current.rev());
    let Observation::WorkspaceLines { lines: Observed::AsOf { value, as_of_ms }, .. } = let_go else { panic!() };
    assert_eq!(value, lines(3, 1));
    assert!(as_of_ms >= before, "as of when it was let go, as lines are once unkept");
    hub.observation_no_longer_kept_by::<WorkspaceLines>("w".into(), Keeper::Hub, now_ms()).await.result().unwrap();
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 4_000).await.result().unwrap();
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), as_of_ms + 1_000).await.result().unwrap();
    assert_eq!(
        told(&mut feed),
        [],
        "saying it again, a read begun before, and one after that finds the same tell none"
    );
}

/// Saying it's gone again, or of what was never read, tells nothing.
#[tokio::test]
async fn an_observation_of_what_is_gone_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
    let (_, list_rev) = listed(&hub).await;
    let mut feed = hub.subscribe_feed();

    hub.observation_gone::<WorkspaceLines>("w".into()).await.result().unwrap();
    hub.observation_gone::<WorkspaceLines>("w".into()).await.result().unwrap();
    hub.observation_gone::<WorkspaceLines>("never-read".into()).await.result().unwrap();

    let told = told(&mut feed);
    let [HubNotice::ObservationRemoved { observation, rev }] = told.as_slice() else {
        panic!("not one removal: {told:?}")
    };
    assert_eq!(*observation, ObservationKey::WorkspaceLines { workspace_id: "w".into() });
    assert!(*rev > list_rev);
    assert_eq!(listed(&hub).await.0, []);
}

/// Working out the same again tells nothing.
#[tokio::test]
async fn what_is_worked_out_replaces_what_was_though_it_was_read_earlier() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_worked_out::<WorkspaceLines>("w".into(), lines(3, 1), 2_000).await.result().unwrap();
    let mut feed = hub.subscribe_feed();

    hub.observation_worked_out::<WorkspaceLines>("w".into(), lines(4, 0), 1_000).await.result().unwrap();

    let changed = told_copy(&mut feed);
    assert_eq!(changed, of_w(as_of(lines(4, 0), 1_000), changed.rev()));
    hub.observation_worked_out::<WorkspaceLines>("w".into(), lines(4, 0), 1_000).await.result().unwrap();
    hub.observation_worked_out::<WorkspaceLines>("w".into(), lines(4, 0), 3_000).await.result().unwrap();
    assert_eq!(told(&mut feed), [], "the same, worked out again");
    assert_eq!(listed(&hub).await.0, [changed], "as of the one that found it");
}

#[tokio::test]
async fn what_is_worked_out_again_stays_as_of_its_read_and_is_nothing_where_nothing_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut feed = hub.subscribe_feed();
    let another = |kept: &mut _| *kept = lines(4, 0);

    hub.observation_worked_out_again::<WorkspaceLines>("w".into(), another).await.result().unwrap();
    assert_eq!(told(&mut feed), []);
    hub.observation_read::<WorkspaceLines>("w".into(), lines(3, 1), 1_000).await.result().unwrap();
    let read = told_copy(&mut feed);
    hub.observation_worked_out_again::<WorkspaceLines>("w".into(), another).await.result().unwrap();

    let changed = told_copy(&mut feed);
    assert_eq!(changed, of_w(as_of(lines(4, 0), 1_000), changed.rev()));
    assert!(changed.rev() > read.rev());
    hub.observation_worked_out_again::<WorkspaceLines>("w".into(), another).await.result().unwrap();
    assert_eq!(told(&mut feed), [], "the same, worked out again");
}

#[tokio::test]
async fn an_observation_of_a_kind_read_again_is_as_of_its_last_read_once_no_longer_kept() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let declaration = super::seen::declaration();
    hub.observation_kept_by::<ProviderDeclared>("example".into(), Keeper::Hub).await.result().unwrap();
    hub.observation_read::<ProviderDeclared>("example".into(), declaration.clone(), 1_000).await.result().unwrap();
    hub.observation_read::<ProviderDeclared>("example".into(), declaration.clone(), 2_000).await.result().unwrap();
    let mut feed = hub.subscribe_feed();

    hub.observation_no_longer_kept_by::<ProviderDeclared>("example".into(), Keeper::Hub, now_ms())
        .await
        .result()
        .unwrap();

    let no_longer = told_copy(&mut feed);
    let as_of_its_last_read = Observed::AsOf { value: declaration, as_of_ms: 2_000 };
    assert_eq!(
        no_longer,
        Observation::ProviderDeclared {
            name: "example".into(),
            declaration: as_of_its_last_read,
            rev: no_longer.rev()
        }
    );
    hub.observation_no_longer_kept_by::<ProviderDeclared>("example".into(), Keeper::Hub, now_ms())
        .await
        .result()
        .unwrap();
    assert_eq!(told(&mut feed), [], "already as of it");
}

use std::sync::Arc;
use std::time::Instant;

use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::computer::{ClientTarget, Grant, Permissions};
use protocol::model::SessionId;

use crate::store::tests::{idle_session, store_with_session};
use crate::store::{Scan, Store};

fn laptop(access: &str) -> ClientTarget {
    ClientTarget { device: "laptop".into(), access: access.into() }
}

fn allow(store: &Store, id: &str, target: ClientTarget) -> bool {
    let grant = Grant { id: id.into(), chat: "s".into(), device: target.device, computer: "Laptop".into() };
    store.allow_on_computer(&grant, &target.access).unwrap()
}

fn permissions(store: &Store) -> Permissions {
    store.computer_permissions(&Scan::new(&Arc::new(Instant::now() + RPC_TIMEOUT))).unwrap()
}

fn ids(store: &Store) -> Vec<String> {
    permissions(store).grants.iter().map(|grant| grant.id.as_str().to_owned()).collect()
}

fn another_chat(store: &Store) -> SessionId {
    let mut stored = idle_session(1);
    stored.session.id = "other".into();
    stored.agent_session_id = Some("other".into());
    store.insert_session(&stored, None).unwrap();
    "other".into()
}

#[test]
fn a_permission_covers_only_its_chat_its_computer_and_the_access_it_was_given_under() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let other = another_chat(&store);
    let chat = SessionId::from("s");
    assert!(allow(&store, "run", laptop("a")));

    assert!(store.computer_allows(&chat, &laptop("a")).unwrap());
    assert!(!store.computer_allows(&chat, &laptop("b")).unwrap());
    let phone = ClientTarget { device: "phone".into(), access: "a".into() };
    assert!(!store.computer_allows(&chat, &phone).unwrap());
    assert!(!store.computer_allows(&other, &laptop("a")).unwrap());
    assert_eq!(
        permissions(&store).grants,
        [Grant { id: "run".into(), chat, device: "laptop".into(), computer: "Laptop".into() }]
    );
}

#[test]
fn allowing_the_same_thing_again_replaces_it_and_each_change_is_told_with_a_newer_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let at_first = permissions(&store);
    let mut told = store.grant_changes();
    allow(&store, "first", laptop("a"));
    assert!(told.has_changed().unwrap());
    let allowed = permissions(&store);
    allow(&store, "second", laptop("b"));
    assert_eq!(ids(&store), ["second"]);

    let again = permissions(&store);
    told.mark_unchanged();
    let deadline = Instant::now() + RPC_TIMEOUT;
    assert_eq!(
        store.revoke_on_computer(&"second".into(), deadline, || Err(rrpc::Error::Unauthorized)).unwrap(),
        Err(rrpc::Error::Unauthorized)
    );
    assert_eq!(ids(&store), ["second"], "by a device with no access");
    assert_eq!(store.revoke_on_computer(&"second".into(), deadline, || Ok(())).unwrap(), Ok(()));
    assert_eq!(store.revoke_on_computer(&"second".into(), deadline, || Ok(())).unwrap(), Ok(()), "gone already");
    assert!(told.has_changed().unwrap());
    assert!(!store.computer_allows(&"s".into(), &laptop("b")).unwrap());
    let revoked = permissions(&store);
    assert!(revoked.grants.is_empty());
    let revisions = [at_first, allowed, again, revoked].map(|permissions| permissions.through);
    assert!(revisions.is_sorted_by(|a, b| a < b), "{revisions:?}");
}

#[test]
fn closing_a_chat_ends_its_permissions_and_a_late_answer_cant_give_it_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    allow(&store, "chat", laptop("a"));

    let mut chat = crate::store::Schedule::new("s".into());
    let changes = store.grant_changes();
    store.change_closed(&mut chat, true, false).unwrap();
    assert!(changes.has_changed().unwrap());

    assert!(ids(&store).is_empty());
    assert!(!allow(&store, "late", laptop("a")));
    store.change_closed(&mut chat, false, false).unwrap();
    assert!(ids(&store).is_empty(), "opening it again brings none back");
}

#[test]
fn turning_a_computers_access_off_or_changing_it_forgets_what_was_allowed_there() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    allow(&store, "run", laptop("a"));
    let phone = ClientTarget { device: "phone".into(), access: "a".into() };
    allow(&store, "other", phone);
    store.forget_other_access(&"laptop".into(), Some(&"a".into())).unwrap();
    assert_eq!(ids(&store), ["run", "other"]);

    store.forget_other_access(&"laptop".into(), Some(&"b".into())).unwrap();
    assert_eq!(ids(&store), ["other"]);
    allow(&store, "run", laptop("b"));
    store.forget_other_access(&"laptop".into(), None).unwrap();
    assert_eq!(ids(&store), ["other"]);
}

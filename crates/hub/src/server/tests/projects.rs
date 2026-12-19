use std::time::Instant;

use protocol::client::projects::{Edit, ProjectList, Rename};

use super::WAIT;
use crate::hub::Hub;
use crate::hub::projects::changes;
use crate::hub::tests::hub_in;
use crate::incoming::ClientAccess;
use crate::server::lists::List;

pub(in crate::server) async fn summaries(hub: &Hub, access: &ClientAccess) -> rrpc::Result<ProjectList> {
    let (list, _) = access.scan_until(Instant::now() + WAIT, |scan| ProjectList::read(hub, scan)).await?;
    Ok(list)
}

fn rename(name: &str) -> Rename {
    Rename { project: "r".into(), name: name.to_owned() }
}

#[tokio::test]
async fn a_rename_during_listing_only_replaces_the_changed_name() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::MachineSettings;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (access, _registration) = ClientAccess::for_test("key");
    let store = hub.store();
    store.register_providers(&["remote"]).unwrap();
    let added = store.add_project(&"a".into(), &"a-repo".into(), "repo", "/a", 0).unwrap();
    let mut waiting = hub.project_changes();
    let list = summaries(&hub, &access).await.unwrap();
    assert_eq!(list.projects[0].id, added.id);
    assert!(
        store
            .change_machine(&ChangeMachine {
                project: added.id,
                provider: "remote".into(),
                expected: added.rev,
                change: MachineChange::Save { settings: MachineSettings::default() },
            })
            .unwrap()
    );
    assert!(!waiting.has_changed().unwrap());

    let unused = store.next_rev().unwrap();
    let _ = hub.apply_rename(access.clone(), rename("Alpha")).await.unwrap();
    assert!(waiting.has_changed().unwrap());
    waiting.borrow_and_update();
    let after = summaries(&hub, &access).await.unwrap();
    assert!(after.through > unused);
    let edited = changes(&list, &after).unwrap();
    assert_eq!(edited.first, Edit::Replace(after.projects[0].clone()));
    assert!(edited.rest.is_empty());

    let _ = hub.apply_rename(access.clone(), rename("Beta")).await.unwrap();
    let _ = hub.apply_rename(access.clone(), rename("Alpha")).await.unwrap();
    let quietly = summaries(&hub, &access).await.unwrap();
    assert!(quietly.through > after.through);
    assert!(changes(&after, &quietly).is_none());
    waiting.borrow_and_update();
    let _ = hub.apply_rename(access.clone(), rename(" Alpha ")).await.unwrap();
    assert!(waiting.has_changed().unwrap());
    assert_eq!(summaries(&hub, &access).await.unwrap(), quietly);
}

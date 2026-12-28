use std::time::Instant;

use protocol::client::projects::{ProjectList, Projects, Rename};
use protocol::client::v7::ClientToHub;
use rrpc::{Context, Delivery, Response};

use super::{WAIT, revocable_service};
use crate::hub::Hub;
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
async fn project_names_ignore_settings_and_advance_when_a_rename_returns_to_the_same_name() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::MachineSettings;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _registration) = revocable_service(hub.clone(), &client);
    let access = &service.access;
    let store = hub.store();
    store.register_providers(&["remote"]).unwrap();
    let added = store.add_project(&"a".into(), &"a-repo".into(), "repo", "/a", 0).unwrap();
    let mut waiting = hub.project_changes();
    let method = ClientToHub::spec().method("Projects.summaries").unwrap();
    let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
    let Response::Feed { initial, next: Some(mut source), .. } =
        service.summaries(cx).await.unwrap().response().unwrap()
    else {
        panic!()
    };
    let list: ProjectList = rrpc::decode(&initial).unwrap();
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
    let Delivery::Value(value, through) = tokio::time::timeout(WAIT, source.next()).await.unwrap().unwrap() else {
        panic!()
    };
    let after: ProjectList = rrpc::decode(&value).unwrap();
    assert_eq!(after.through.get(), through);
    assert!(after.through > unused);
    assert_eq!(after.projects[0].name, "Alpha");

    let _ = hub.apply_rename(access.clone(), rename("Beta")).await.unwrap();
    let _ = hub.apply_rename(access.clone(), rename("Alpha")).await.unwrap();
    let quietly = summaries(&hub, access).await.unwrap();
    assert!(quietly.through > after.through);
    assert_eq!(after.projects, quietly.projects);
    let progress = tokio::time::timeout(WAIT, source.next()).await.unwrap().unwrap();
    assert!(matches!(progress, Delivery::Progress(through) if through == quietly.through.get()));
    waiting.borrow_and_update();
    let _ = hub.apply_rename(access.clone(), rename(" Alpha ")).await.unwrap();
    assert!(waiting.has_changed().unwrap());
    assert_eq!(summaries(&hub, access).await.unwrap(), quietly);
}

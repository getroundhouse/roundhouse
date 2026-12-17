use std::time::Instant;

use protocol::client::projects::{Edit, ProjectList, Rename};
use protocol::client::records::ProjectRename;
use protocol::client::{ClientRequest, ClientResponse, ErrorCode};

use super::{WAIT, unread_connection, unread_greeting};
use crate::hub::Hub;
use crate::hub::projects::changes;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::incoming::ClientAccess;
use crate::server::dispatch;
use crate::server::lists::List;
use crate::store::{Renaming, SavedRename};

pub(in crate::server) async fn summaries(hub: &Hub, access: &ClientAccess) -> rrpc::Result<ProjectList> {
    let (list, _) = access.scan_until(Instant::now() + WAIT, |scan| ProjectList::read(hub, scan)).await?;
    Ok(list)
}

fn rename(name: &str) -> Rename {
    Rename { project: "r".into(), name: name.to_owned() }
}

#[tokio::test]
async fn a_rename_recovers_its_original_name_and_revision_after_another_edit_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (access, revoke) = ClientAccess::for_test("one");
    let (other, _other_connection) = ClientAccess::for_test("two");
    let issued = u64::try_from(crate::store::now_ms()).unwrap();
    let first = || rename(" Alpha ");
    let key = |access: &ClientAccess, request: &Rename| access.rename_key(b"a", Some(issued), request).unwrap();
    let retry = || Some(key(&access, &first()));
    let before = hub.project_list().await.unwrap();
    let Renaming::Applied(alpha) = hub.apply_rename(access.clone(), first(), retry()).await.unwrap() else { panic!() };
    let beta = rename("Beta");
    let second = other.rename_key(b"a", Some(issued), &beta).unwrap();
    let Renaming::Applied(latest) = hub.apply_rename(other.clone(), beta, Some(second)).await.unwrap() else {
        panic!()
    };
    drop(hub);

    let hub = hub_in_again(dir.path());
    let before_retry = hub.store().current_rev().unwrap();
    let waiting = hub.project_changes();
    let mut feed = hub.subscribe_feed();
    let again = hub.apply_rename(access.clone(), first(), retry()).await.unwrap();
    let Renaming::Recorded(saved) = again else { panic!() };
    assert_eq!(saved, SavedRename::Renamed { name: "Alpha".into(), revision: alpha.rev });
    for (caller, request) in [
        (&access, Rename { project: "another".into(), ..first() }),
        (&access, rename("Alpha")),
        (&access, rename("Gamma")),
    ] {
        let reused = Some(key(caller, &request));
        let conflict = hub.apply_rename(caller.clone(), request, reused).await.err().unwrap();
        assert_eq!(conflict.code, ErrorCode::Conflict);
    }
    let after = hub.project_list().await.unwrap();
    assert_eq!(after.repositories, before.repositories);
    assert_eq!(after.projects, [*latest]);
    assert_eq!(summaries(&hub, &access).await.unwrap().projects[0].name, "Beta");
    assert_eq!(hub.store().current_rev().unwrap(), before_retry);
    assert!(!waiting.has_changed().unwrap());
    assert!(feed.try_recv().is_err());
    let queued = retry();
    let fresh = rename("Revoked");
    let unused = access.rename_key(b"before-revocation", Some(issued), &fresh).unwrap();
    revoke.send_replace(true);
    let denied = hub.apply_rename(access.clone(), fresh, Some(unused)).await.err().unwrap();
    assert_eq!(denied.code, ErrorCode::Unauthorized);
    assert_eq!(hub.store().current_rev().unwrap(), before_retry);
    assert_eq!(hub.project_list().await.unwrap().projects, after.projects);
    assert!(!waiting.has_changed().unwrap());
    let refused = hub.apply_rename(access.clone(), first(), queued).await.err().unwrap();
    assert_eq!(refused.code, ErrorCode::Unauthorized);
    assert_eq!(summaries(&hub, &access).await.unwrap_err(), rrpc::Error::Unauthorized);
}

#[tokio::test]
async fn an_id_only_receipt_can_answer_the_record_request_but_cannot_prove_the_original_name() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (link, _registration) = unread_connection();
    let request = rename("Alpha");
    let historical = link.access.rename_key(b"old", None, &request).unwrap().operation;
    let saved = serde_json::from_str(r#"{"project":"r"}"#).unwrap();
    historical.save_control(&hub, saved).await.unwrap();
    let json = |id: &str, name: &str| {
        let greeting = unread_greeting(Some(id));
        let request = ClientRequest::ProjectRename(ProjectRename { id: "r".into(), name: name.to_owned() });
        dispatch::handle::<ClientResponse>(&hub, &link, greeting, request)
    };
    let beta = json("new", "Beta").await.unwrap();
    assert_eq!(json("old", "Alpha").await.unwrap(), beta);
    assert_eq!(json("old", "Gamma").await.unwrap_err().code, ErrorCode::Conflict);
    let key = link.access.rename_key(b"old", Some(1), &request).unwrap();
    let replay = hub.apply_rename(link.access.clone(), request, Some(key)).await.unwrap();
    assert!(matches!(replay, Renaming::Historical));
    assert_eq!(summaries(&hub, &link.access).await.unwrap().projects[0].name, "Beta");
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
    let _ = hub.apply_rename(access.clone(), rename("Alpha"), None).await.unwrap();
    assert!(waiting.has_changed().unwrap());
    waiting.borrow_and_update();
    let after = summaries(&hub, &access).await.unwrap();
    assert!(after.through > unused);
    let edited = changes(&list, &after).unwrap();
    assert_eq!(edited.first, Edit::Replace(after.projects[0].clone()));
    assert!(edited.rest.is_empty());

    let _ = hub.apply_rename(access.clone(), rename("Beta"), None).await.unwrap();
    let _ = hub.apply_rename(access.clone(), rename("Alpha"), None).await.unwrap();
    let quietly = summaries(&hub, &access).await.unwrap();
    assert!(quietly.through > after.through);
    assert!(changes(&after, &quietly).is_none());
    waiting.borrow_and_update();
    let _ = hub.apply_rename(access.clone(), rename(" Alpha "), None).await.unwrap();
    assert!(waiting.has_changed().unwrap());
    assert_eq!(summaries(&hub, &access).await.unwrap(), quietly);
}

/// A hub rolled back finds the receipt of a rename this one did by the caller it takes from the client's hello, which
/// is the key for an app that names its device by it. For a client whose hello named no device it finds none, so the
/// rename runs again.
#[tokio::test]
async fn after_rollback_the_former_json_lookup_finds_the_id_and_rereads_beta() {
    use crate::retries::Attempts;
    use crate::store::operations::Saved;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let (link, _registration) = unread_connection();
    let json = |id: &str, name: &str| {
        let greeting = unread_greeting(Some(id));
        let request = ClientRequest::ProjectRename(ProjectRename { id: "r".into(), name: name.to_owned() });
        dispatch::handle::<ClientResponse>(&hub, &link, greeting, request)
    };
    json("original", "Alpha").await.unwrap();
    let beta = json("later", "Beta").await.unwrap();
    let waiting = hub.project_changes();
    let request = ClientRequest::ProjectRename(ProjectRename { id: "r".into(), name: "Alpha".into() });
    let id = "original".into();
    let policy = crate::retries::policy(request.durable_method(), Some(&id), request.retry()).unwrap();
    let attempts = Attempts::<ClientResponse>::default();
    let former =
        attempts.enter(Some(link.access.key.as_str()), policy, true, &request).unwrap().unwrap().operation().unwrap();
    let saved = hub.recorded(former).await.unwrap().unwrap();
    assert_eq!(saved, Saved::Project("r".into()));
    assert_eq!(crate::server::replay::replay(&hub, saved, &request).await.unwrap(), beta);
    assert_eq!(json("original", "Alpha").await.unwrap(), beta);
    assert!(!waiting.has_changed().unwrap());
}

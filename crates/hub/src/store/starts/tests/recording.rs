use protocol::client::chat_lists::WorkspaceChange;
use protocol::client::related_records::{Start, Target};
use protocol::fixtures::start_follow;
use protocol::model::{Workspace, WorkspaceStatus};

use super::super::StartRecorded;
use super::started::{key, lisbon, lisbon_id, pending, record, start};
use crate::store::tests::{store_with_chat, with_scan};
use crate::store::{StoreError, View};

#[test]
fn a_start_is_recorded_being_made_with_its_follow_in_one_commit_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let caller = protocol::model::ChatId::from("s");
    let mut starts = store.watch(View::Related(caller.clone()));
    let unrelated = store.watch(View::Related("other".into()));
    let index = store.watch_index();
    let (_, mut rows) = with_scan(|scan| index.snapshot(&store, scan, |_, _| None, |_| {})).unwrap();

    let Some(StartRecorded::Started { workspace, follow }) = record(&store, &lisbon(), "toolu_f") else {
        panic!("not started")
    };

    with_scan(|scan| index.refresh_changed(&store, scan, |_, _| None, |_| {})).unwrap();
    let listed = std::iter::from_fn(|| rows.try_recv().ok());
    assert!(listed.into_iter().any(|change| matches!(change, WorkspaceChange::Put(row) if row.id == lisbon_id())));
    assert!(starts.has_changed().unwrap());
    starts.borrow_and_update();
    assert!(!unrelated.has_changed().unwrap());
    let destination = Start { call: "toolu_f".into(), target: Target::Workspace(lisbon_id()) };
    assert_eq!(store.list_related_records(&caller).unwrap().starts, [destination]);
    assert_eq!((workspace.status, workspace.name.as_str()), (WorkspaceStatus::Creating, "lisbon"));
    assert_eq!(workspace.started_by, lisbon().started_by, "the chat whose agent started it, by its call");
    assert_eq!(follow, start_follow("f", "w-lisbon"));
    assert_eq!(store.follow_of_key(&"s".into(), &key("toolu_f")).unwrap(), Some(follow.clone()));
    assert_eq!(pending(&store), Some(start()));
    assert!(store.workspaces_with_follows().unwrap().is_empty(), "GitHub has nothing to read of it");
    assert!(store.open_follows(&"s".into()).unwrap().contains(&follow));
    let again = Workspace { id: "w-again".into(), instance_id: "w-again".into(), ..lisbon() };
    assert_eq!(record(&store, &again, "toolu_f"), Some(StartRecorded::Again(follow)), "an ask heard twice");
    assert!(matches!(store.get_workspace(&again.id), Err(StoreError::NotFound { .. })));
    assert!(!starts.has_changed().unwrap());

    store.discard_workspace(&workspace.id, "creation failed").unwrap();
    assert!(starts.has_changed().unwrap());
    assert!(store.list_related_records(&caller).unwrap().starts.is_empty());
    assert!(!unrelated.has_changed().unwrap());
}

#[test]
fn a_start_under_a_name_taken_records_nothing_so_the_next_is_tried() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let taken = Workspace { name: "alder".into(), branch: "alder".into(), ..lisbon() };

    assert_eq!(record(&store, &taken, "toolu_f"), None);

    assert_eq!(store.follow_of_key(&"s".into(), &key("toolu_f")).unwrap(), None);
    assert!(matches!(store.get_workspace(&lisbon_id()), Err(StoreError::NotFound { .. })));
    assert!(matches!(record(&store, &lisbon(), "toolu_f"), Some(StartRecorded::Started { .. })));
}

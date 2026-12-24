use protocol::client::sidebar::{Edit, EditOutcome, Icon, Section, SectionId};
use protocol::model::{Title, WorkspaceId};

use crate::store::tests::{open_in, store_with_session};
use crate::store::{Ended, Move, Store};

fn apply(store: &Store, edit: &Edit) -> EditOutcome {
    store.edit_sidebar(edit).unwrap()
}

fn create(store: &Store, name: &str) -> SectionId {
    let EditOutcome::Created { id } = apply(store, &Edit::Create { name: name.into(), icon: None }) else {
        panic!("section missing");
    };
    id
}

#[test]
fn moving_a_workspace_leaves_empty_sections_in_place_and_unpinning_keeps_its_section() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = create(&store, "  New routes  ");
    let second = create(&store, "Fare changes");
    let move_to = |section| apply(&store, &Edit::Move { workspace: "w".into(), section });
    let pin = |pinned| apply(&store, &Edit::Pin { workspace: "w".into(), pinned });

    assert_eq!(move_to(Some(first.clone())), EditOutcome::Applied);
    assert_eq!(pin(true), EditOutcome::Applied);
    assert_eq!(move_to(Some(second.clone())), EditOutcome::Applied);
    let moved = store.sidebar(None).unwrap();
    assert_eq!(moved.pinned, [WorkspaceId::from("w")]);
    assert_eq!(
        moved.sections,
        [
            Section { id: first, name: "New routes".into(), icon: None, workspaces: vec![] },
            Section { id: second.clone(), name: "Fare changes".into(), icon: None, workspaces: vec!["w".into()] },
        ]
    );
    assert_eq!(move_to(Some(second.clone())), EditOutcome::Applied);
    assert_eq!(pin(true), EditOutcome::Applied);
    assert_eq!(store.sidebar(None).unwrap(), moved);

    assert_eq!(pin(false), EditOutcome::Applied);
    let unpinned = store.sidebar(None).unwrap();
    assert!(unpinned.pinned.is_empty());
    assert_eq!(unpinned.sections, moved.sections);
    assert_eq!(move_to(None), EditOutcome::Applied);
    assert!(store.sidebar(None).unwrap().sections[1].workspaces.is_empty());

    assert_eq!(move_to(Some(second.clone())), EditOutcome::Applied);
    assert_eq!(pin(true), EditOutcome::Applied);
    assert_eq!(apply(&store, &Edit::Remove { id: second }), EditOutcome::Applied);
    let removed = store.sidebar(None).unwrap();
    assert_eq!(removed.sections, moved.sections[..1]);
    assert_eq!(removed.pinned, moved.pinned);
}

#[test]
fn section_order_and_icons_survive_a_restart_and_stale_edits_leave_them_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = create(&store, "First");
    let second = create(&store, "Second");
    let third = create(&store, "Third");
    let reorder = |id, before| apply(&store, &Edit::Reorder { id, before });
    assert_eq!(reorder(third.clone(), Some(first.clone())), EditOutcome::Applied);
    assert_eq!(reorder(first.clone(), None), EditOutcome::Applied);
    let rename = |id, name| apply(&store, &Edit::Rename { id, name, icon: Some(Icon::ListChecks) });
    assert_eq!(rename(second.clone(), "Checklist".into()), EditOutcome::Applied);
    let expected = store.sidebar(None).unwrap();
    assert_eq!(expected.sections.iter().map(|s| &s.id).collect::<Vec<_>>(), [&third, &second, &first]);
    assert_eq!(expected.sections[1].name, "Checklist");
    assert_eq!(expected.sections[1].icon, Some(Icon::ListChecks));

    assert_eq!(rename(second, " ".into()), EditOutcome::InvalidName);
    assert_eq!(rename(first, "x".repeat(Title::MOST_TYPED_CHARS + 1)), EditOutcome::InvalidName);
    assert_eq!(reorder(third.clone(), Some("gone".into())), EditOutcome::MissingSection);
    assert_eq!(
        apply(&store, &Edit::Move { workspace: "w".into(), section: Some("gone".into()) }),
        EditOutcome::MissingSection
    );
    assert_eq!(
        apply(&store, &Edit::Move { workspace: "gone".into(), section: Some(third) }),
        EditOutcome::MissingWorkspace
    );
    assert_eq!(apply(&store, &Edit::Pin { workspace: "gone".into(), pinned: true }), EditOutcome::MissingWorkspace);
    drop(store);
    assert_eq!(open_in(dir.path()).sidebar(None).unwrap(), expected);
}

#[test]
fn deleting_an_archive_releases_its_membership_and_pin_but_keeps_its_section() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = create(&store, "First");
    let workspace = WorkspaceId::from("w");
    assert_eq!(
        apply(&store, &Edit::Move { workspace: workspace.clone(), section: Some(id.clone()) }),
        EditOutcome::Applied
    );
    assert_eq!(apply(&store, &Edit::Pin { workspace: workspace.clone(), pinned: true }), EditOutcome::Applied);
    store.start_move(&workspace, Move::Archive).unwrap().unwrap();
    let archived = store.end_move(&workspace, Move::Archive, Ended::Done).unwrap().0;
    drop(store);

    let store = open_in(dir.path());
    let before = store.sidebar(None).unwrap();
    assert_eq!(before.sections[0].workspaces, std::slice::from_ref(&workspace));
    assert_eq!(before.pinned, std::slice::from_ref(&workspace));
    let changes = store.sidebar_changes();
    store.delete_archive(&workspace, archived.rev).unwrap();

    assert!(changes.has_changed().unwrap());
    let after = store.sidebar(None).unwrap();
    assert!(after.through > before.through);
    assert!(after.pinned.is_empty());
    assert_eq!(after.sections, [Section { id, name: "First".into(), icon: None, workspaces: vec![] }]);
}

#[test]
fn a_failed_revision_rolls_back_the_move_without_waking_subscribers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let section = create(&store, "Planning");
    let before = store.sidebar(None).unwrap();
    let changes = store.sidebar_changes();

    store.refuse_revisions();
    let edit = Edit::Move { workspace: "w".into(), section: Some(section) };
    assert!(matches!(store.edit_sidebar(&edit), Err(crate::store::StoreError::Database(_))));
    store.give_revisions();

    assert!(!changes.has_changed().unwrap());
    assert_eq!(store.sidebar(None).unwrap(), before);
    assert_eq!(apply(&store, &edit), EditOutcome::Applied);
    assert!(changes.has_changed().unwrap());
}

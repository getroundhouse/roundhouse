use protocol::model::{InstanceId, Workspace, WorkspaceStatus};

use super::*;
use crate::store::WorkspacePlacement;

fn with_providers(dir: &std::path::Path) -> Store {
    let store = crate::store::tests::store_with_session(dir);
    store.register_providers(&["local", "incus", "ec2"]).unwrap();
    store
}

fn being_made(store: &Store, name: &str, later: i64) -> Workspace {
    let mut workspace = store.get_workspace(&"w".into()).unwrap();
    workspace.created_at_ms += later;
    workspace.id = name.into();
    workspace.name = name.into();
    workspace.instance_id = format!("{name}-instance").as_str().into();
    workspace.provider = "incus".into();
    workspace.status = WorkspaceStatus::Creating;
    store.insert_workspace(&workspace, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    workspace
}

fn stages(store: &Store) -> Vec<(String, InstanceStage)> {
    store.recorded_instances().unwrap().into_iter().map(|i| (i.id.to_string(), i.stage)).collect()
}

#[test]
fn a_workspaces_instance_is_recorded_with_it_before_its_made_and_until_its_destroyed() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());

    let workspace = being_made(&store, "birch", 1);
    let recorded = store.recorded_instances().unwrap();
    store.instance_made(&workspace.instance_id).unwrap();
    let made = stages(&store);
    store.instance_destroying(&workspace.instance_id).unwrap();
    let destroying = stages(&store);
    store.instance_destroyed(&workspace.instance_id).unwrap();

    let birch = RecordedInstance {
        id: "birch-instance".into(),
        provider: "incus".into(),
        stage: InstanceStage::Creating,
        created_at_ms: workspace.created_at_ms,
    };
    assert_eq!(recorded[1], birch, "{recorded:?}");
    assert_eq!(recorded[0].stage, InstanceStage::Ready, "a workspace that's ready has one that's made");
    assert_eq!(made[1], ("birch-instance".into(), InstanceStage::Ready));
    assert_eq!(destroying[1], ("birch-instance".into(), InstanceStage::Destroying));
    assert_eq!(stages(&store), [("w".into(), InstanceStage::Ready)]);
}

/// Restoring an ephemeral workspace makes its destroyed instance again.
#[test]
fn an_instance_destroyed_is_recorded_again_before_its_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    let workspace = being_made(&store, "birch", 1);
    store.instance_made(&workspace.instance_id).unwrap();

    let while_recorded = store.instance_creating(&workspace.instance_id, &"incus".into());
    store.instance_destroying(&workspace.instance_id).unwrap();
    store.instance_destroyed(&workspace.instance_id).unwrap();
    store.instance_creating(&workspace.instance_id, &"incus".into()).unwrap();

    assert!(while_recorded.is_err(), "{while_recorded:?}");
    // By its ID, since it's recorded again at the time it is, which can be the millisecond `w` was made in, and then
    // it's listed first.
    let recorded = store.recorded_instances().unwrap();
    let again = recorded.iter().find(|instance| instance.id.as_str() == "birch-instance").unwrap();
    assert_eq!((again.provider.as_str(), again.stage), ("incus", InstanceStage::Creating), "{recorded:?}");
}

#[test]
fn a_workspace_given_another_workspaces_instance_isnt_made() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    let mut workspace = store.get_workspace(&"w".into()).unwrap();
    workspace.id = "birch".into();
    workspace.name = "birch".into();

    let made = store.insert_workspace(&workspace, &WorkspacePlacement::local_checkout("/repo"), None);

    assert!(made.is_err(), "{made:?}");
    assert!(store.get_workspace(&"birch".into()).is_err(), "nor is the workspace recorded");
}

#[test]
fn a_destroy_doesnt_become_a_make_when_a_create_answers_late() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    let workspace = being_made(&store, "birch", 1);

    store.instance_destroying(&workspace.instance_id).unwrap();
    store.instance_made(&workspace.instance_id).unwrap();

    assert_eq!(stages(&store)[1], ("birch-instance".into(), InstanceStage::Destroying));
}

#[test]
fn what_the_last_run_left_part_way_is_taken_to_be_destroyed_until_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    being_made(&store, "birch", 1);
    let destroying = being_made(&store, "cedar", 2);
    store.instance_made(&destroying.instance_id).unwrap();
    store.instance_destroying(&destroying.instance_id).unwrap();

    let unfinished = store.take_unfinished_instances().unwrap();
    let again = store.take_unfinished_instances().unwrap();

    let ids: Vec<_> = unfinished.iter().map(|i| (i.id.to_string(), i.stage)).collect();
    let expected = [("birch-instance", InstanceStage::Destroying), ("cedar-instance", InstanceStage::Destroying)];
    assert_eq!(ids, expected.map(|(id, stage)| (id.to_string(), stage)));
    assert_eq!(again, unfinished, "still there until they're destroyed");
    assert_eq!(stages(&store)[0], ("w".into(), InstanceStage::Ready), "one that's made is left alone");
}

#[test]
fn a_base_image_is_its_project_s_once_built_and_one_left_being_built_is_destroyed_by_the_next_hub() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    let (project, provider) = ("r".into(), "incus".into());

    store.base_image_building(&"old".into(), &project, &provider).unwrap();
    let current = |provider: &str| store.current_base_image(&project, &provider.into()).unwrap().map(|image| image.id);
    let while_building = current("incus");
    store.base_image_built(&"old".into(), &[("repo-r".into(), "abc123".into())].into(), None).unwrap();
    store.base_image_building(&"new".into(), &project, &provider).unwrap();
    let with_another_building = current("incus");
    let elsewhere = current("ec2");
    let unfinished: Vec<_> = store.take_unfinished_instances().unwrap().into_iter().map(|i| i.id.to_string()).collect();
    store.instance_destroyed(&"old".into()).unwrap();
    let once_destroyed = current("incus");

    assert_eq!(while_building, None, "one being built is no workspace's to copy");
    assert_eq!(with_another_building, Some("old".into()), "the newest that was built");
    assert_eq!(elsewhere, None, "an image is one provider's");
    assert_eq!(unfinished, ["new"], "the build an earlier hub left, and not the image it built");
    assert_eq!(once_destroyed, None);
}

#[test]
fn a_projects_built_images_on_one_provider_are_listed_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_providers(dir.path());
    let (project, provider) = ("r".into(), "incus".into());
    let built = |id: &str, provider: &str, commit: &str| {
        store.base_image_building(&id.into(), &project, &provider.into()).unwrap();
        store.base_image_built(&id.into(), &[("repo-r".into(), commit.into())].into(), None).unwrap();
    };

    built("first", "incus", "aaa");
    built("second", "incus", "bbb");
    built("elsewhere", "ec2", "bbb");
    built("third", "incus", "ccc");
    built("fourth", "incus", "ccc");
    store.base_image_building(&"fifth".into(), &project, &provider).unwrap();

    let current = store.current_base_image(&project, &provider).unwrap().unwrap();
    assert_eq!(
        (current.id.as_str(), current.commits[&protocol::model::RepositoryId::from("repo-r")].as_str()),
        ("fourth", "ccc"),
        "the newest that was built"
    );
    let images = store.base_images_newest_first(&project, &provider).unwrap();
    let ids: Vec<_> = images.iter().map(InstanceId::as_str).collect();
    assert_eq!(ids, ["fourth", "third", "second", "first"], "only finished builds on this provider");
}

#[test]
fn an_admission_that_expires_before_it_can_write_leaves_the_ticket_unused() {
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let store = crate::store::tests::store_with_session(dir.path());
    let secret = protocol::dialing::TicketSecret::from("one-use".to_owned());
    assert!(store.instance_ticket(&"w".into(), &secret).unwrap());
    let (sent, result) = std::sync::mpsc::channel();
    let deadline = std::thread::scope(|scope| {
        let writer = store.holding_writes();
        scope.spawn(|| {
            // `Store::admit_worker` waits on `parking_lot::Mutex::try_lock_until`, which takes `std::time::Instant`
            // with no injectable clock.
            let deadline = Instant::now() + Duration::from_millis(50);
            sent.send((deadline, store.admit_worker(&secret, "waiting", deadline).unwrap())).unwrap();
        });
        let expired = result.recv_timeout(waiting::LIMIT);
        drop(writer);
        let (deadline, admission) = expired.expect("admission must end while the writer is held");
        assert!(matches!(admission, WorkerAdmission::Cancelled));
        deadline
    });

    // A task that starts late finds a free writer, even though it has no time left.
    assert!(matches!(store.admit_worker(&secret, "late", deadline).unwrap(), WorkerAdmission::Cancelled));
    let fresh = store.admit_worker(&secret, "fresh", Instant::now() + waiting::LIMIT).unwrap();
    assert!(matches!(fresh, WorkerAdmission::Admitted(id) if id == InstanceId::from("w")));
}

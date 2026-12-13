use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{InstanceId, ProviderName, RepoUrl, WorkspaceStatus};
use protocol::worker::WorkerRequest;

use super::Ages;
use crate::hub::Hub;
use crate::hub::observations::ProviderImages;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, hub_keeping_base_images};

fn given(path: &Path) -> (Arc<Hub>, Arc<Asked>) {
    let (hub, asked) = hub_keeping_base_images(path, Ages::DEFAULT, |_| None);
    let url = RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&url)).unwrap();
    (hub, asked)
}

fn current(hub: &Hub) -> InstanceId {
    hub.store.current_base_image(&"r".into(), &ProviderName::from(ProviderName::LOCAL)).unwrap().unwrap().id
}

#[tokio::test]
async fn rollback_requires_a_disk_the_provider_can_still_supply() {
    use protocol::client::machines::{ChangeMachine, MachineChange};

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let older = current(&hub);
    let newest = hub.build_another_base_image(&made.project_id, &made.provider).await.unwrap();
    let rollback = ChangeMachine {
        project: made.project_id.clone(),
        provider: made.provider.clone(),
        expected: hub.store.get_project(&made.project_id).unwrap().rev,
        change: MachineChange::RollBack { image: older.clone() },
    };
    asked.fail_lists(true);
    assert!(hub.change_machine(rollback.clone()).await.is_err());
    assert_eq!(current(&hub), newest);

    asked.fail_lists(false);
    hub.provider(&made.provider).unwrap().destroy(&older).await.unwrap();
    assert_eq!(hub.change_machine(rollback).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(current(&hub), newest);
    assert_eq!(hub.observation_value::<ProviderImages>(&made.provider), Some([newest].into()));
}

#[tokio::test]
async fn two_workspaces_share_one_replacement_when_the_snapshot_is_deleted_outside_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let make = |name: &str| hub.workspace_create("r".into(), Some(name.into()), None, None);
    let first = make("birch").await.unwrap();
    let lost = current(&hub);
    let provider = hub.provider(&first.provider).unwrap();
    let unrelated = InstanceId::from("another-project");
    provider.create(&unrelated, None, None).await.unwrap();
    provider.make_base_image(&unrelated).await.unwrap();
    provider.destroy(&lost).await.unwrap();
    assert_eq!(current(&hub), lost);

    let (second, third) = tokio::join!(make("rowan"), make("ash"));

    let copies = [second.unwrap().instance_id, third.unwrap().instance_id];
    let replacement = current(&hub);
    assert_ne!(replacement, lost);
    assert_eq!(asked.base_images_made(), [lost, unrelated.clone(), replacement.clone()]);
    for id in copies {
        assert!(asked.instances_made().contains(&(id, Some(replacement.clone()))));
    }
    assert!(provider.list().await.unwrap().iter().any(|instance| instance.instance_id == first.instance_id));
    assert_eq!(hub.observation_value::<ProviderImages>(&first.provider), Some([unrelated, replacement].into()));
}

#[tokio::test]
async fn restoring_an_archive_rebuilds_its_missing_base_image_without_rolling_back() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    hub.workspace_archive(made.id.clone(), false).await.unwrap();
    let older = current(&hub);
    let lost = hub.build_another_base_image(&made.project_id, &made.provider).await.unwrap();
    hub.provider(&made.provider).unwrap().destroy(&lost).await.unwrap();

    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();

    assert_eq!(restored.status, WorkspaceStatus::Ready);
    let replacement = current(&hub);
    assert_ne!(lost, replacement);
    assert_ne!(older, replacement);
    assert_eq!(hub.observation_value::<ProviderImages>(&made.provider), Some([older, replacement.clone()].into()));
    assert_eq!(asked.instances_made().last(), Some(&(made.instance_id, Some(replacement))));
}

#[tokio::test]
async fn a_failed_list_cannot_authorize_a_rebuild_even_after_a_copy_says_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let make = |name: &str| hub.workspace_create("r".into(), Some(name.into()), None, None);
    let first = make("birch").await.unwrap();
    let lost = current(&hub);
    let before = hub.observations.timed_value::<ProviderImages>(&first.provider);
    assert_eq!(before.as_ref().unwrap().1, [lost.clone()].into());
    hub.provider(&first.provider).unwrap().destroy(&lost).await.unwrap();
    asked.fail_lists(true);

    let error = make("rowan").await.unwrap_err();

    assert!(error.message.contains("provider unavailable"), "{error:?}");
    assert_eq!(hub.observations.timed_value::<ProviderImages>(&first.provider), before);
    assert_eq!(current(&hub), lost);
    assert_eq!(asked.base_images_made(), std::slice::from_ref(&lost));
    asked.fail_lists(false);
    make("ash").await.unwrap();
    assert_ne!(current(&hub), lost);
    assert_eq!(hub.observation_value::<ProviderImages>(&first.provider), Some([current(&hub)].into()));
}

#[tokio::test]
async fn a_provider_programs_not_found_is_not_enough_when_it_still_lists_the_image() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let image = current(&hub);
    asked.refuse_copies(ApiError::new(ErrorCode::NotFound, "missing another resource"));

    let error = hub.workspace_create("r".into(), Some("ash".into()), None, None).await.unwrap_err();

    assert!(error.message.contains("missing another resource"));
    assert_eq!(asked.base_images_made(), [image]);
}

#[tokio::test]
async fn an_image_disappearing_again_does_not_start_an_endless_series_of_builds() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let provider = hub.provider(&made.provider).unwrap();
    provider.destroy(&current(&hub)).await.unwrap();
    asked.refuse_copies(ApiError::new(ErrorCode::NotFound, "copy unavailable"));

    let error = hub.workspace_create("r".into(), Some("ash".into()), None, None).await.unwrap_err();

    assert!(error.message.contains("copy unavailable"));
    assert_eq!(asked.base_images_made().len(), 2);
}

#[tokio::test]
async fn a_missing_snapshot_does_not_count_towards_the_two_images_kept_after_a_build() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = given(dir.path());
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let first = current(&hub);
    let provider = hub.provider(&made.provider).unwrap();
    let build = || hub.build_another_base_image(&made.project_id, &made.provider);
    let lost = build().await.unwrap();
    provider.destroy(&lost).await.unwrap();

    let latest = build().await.unwrap();

    assert!(provider.list().await.unwrap().iter().any(|image| image.instance_id == first));
    assert!(hub.store.recorded_instance(&lost).unwrap().is_some(), "the hub still knows about that build");
    assert_eq!(hub.observation_value::<ProviderImages>(&made.provider), Some([first, latest].into()));
}

#[tokio::test]
async fn a_failed_replacement_leaves_no_active_image_even_when_the_provider_has_an_older_one() {
    let dir = tempfile::tempdir().unwrap();
    let starts = AtomicUsize::new(0);
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, move |request| {
        if matches!(request, WorkerRequest::PrepareBaseImage(_)) && starts.fetch_add(1, Ordering::SeqCst) == 2 {
            return Some(Err(ApiError::new(ErrorCode::Worker, "couldn't prepare the replacement")));
        }
        None
    });
    let url = RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&url)).unwrap();
    let make = |name: &str| hub.workspace_create("r".into(), Some(name.into()), None, None);
    let first = make("birch").await.unwrap();
    let older = current(&hub);
    let lost = hub.build_another_base_image(&first.project_id, &first.provider).await.unwrap();
    let provider = hub.provider(&first.provider).unwrap();
    provider.destroy(&lost).await.unwrap();
    let before = hub.store.recorded_instances().unwrap();

    let error = make("ash").await.unwrap_err();

    assert!(error.message.contains("couldn't prepare the replacement"), "{error:?}");
    assert_eq!(hub.store.recorded_instances().unwrap(), before);
    assert_eq!(current(&hub), lost, "the last completed build stays on record");
    let images = hub.read_project_images(&first.project_id, &first.provider, provider.as_ref()).await.unwrap();
    assert_eq!(images.active, None);
    assert_eq!(images.available, std::slice::from_ref(&older));

    let retry = make("rowan").await.unwrap();
    let replacement = current(&hub);
    assert_ne!(replacement, lost);
    assert_ne!(replacement, older);
    assert_eq!(asked.base_images_made(), [older.clone(), lost, replacement.clone()]);
    assert_eq!(asked.instances_made().last(), Some(&(retry.instance_id, Some(replacement.clone()))));
    let images = hub.read_project_images(&first.project_id, &first.provider, provider.as_ref()).await.unwrap();
    assert_eq!(images.active.as_ref(), Some(&replacement));
    assert_eq!(images.available, [replacement, older]);
}

#[tokio::test]
async fn cleanup_waits_for_a_successful_list_and_then_keeps_two_actual_images() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = given(dir.path());
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let build = || hub.build_another_base_image(&first.project_id, &first.provider);
    build().await.unwrap();
    let before = hub.observations.timed_value::<ProviderImages>(&first.provider);
    asked.fail_lists(true);

    let third = build().await.unwrap();

    assert_eq!(asked.instances_destroyed(), 0);
    assert_eq!(hub.observations.timed_value::<ProviderImages>(&first.provider), before);
    asked.fail_lists(false);
    let fourth = build().await.unwrap();
    assert_eq!(asked.instances_destroyed(), 2);
    assert_eq!(hub.observation_value::<ProviderImages>(&first.provider), Some([third, fourth].into()));
}

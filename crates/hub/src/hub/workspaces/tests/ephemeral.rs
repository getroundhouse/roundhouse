use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures;
use protocol::model::{self, GitFile, RepoUrl, Workspace, WorkspaceStatus};
use protocol::provider::{ClonePersistence, WorkerEnvironment, WorkerFilesystem};
use protocol::worker::{
    ArchivedBranch, ArchivedBundle, ArchivedGit, CaptureArchive, GitStatus, RemoveWorkspace, RepoSource,
    RestoreWorkspace, WorktreeThere,
};

use super::recovering::{left_archived, left_moving};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_environment};
use crate::hub::tests::described;
use crate::store::{InstanceStage, Move, WorkspacePlacement};

fn ephemeral_env() -> WorkerEnvironment {
    WorkerEnvironment {
        filesystem: WorkerFilesystem::Separate,
        clones: ClonePersistence::Ephemeral,
        ..WorkerEnvironment::default()
    }
}

fn remote_url() -> RepoUrl {
    RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap()
}

fn sample_archived() -> ArchivedGit {
    ArchivedGit {
        branches: vec![ArchivedBranch {
            name: "birch/start".into(),
            commit: "c0ffee".into(),
            origin_branch: Some("birch/start".into()),
        }],
        bundle: Some(ArchivedBundle::from(b"BODY".as_slice())),
        bundle_omitted: false,
    }
}

fn hub_ephemeral(dir: &std::path::Path) -> (Arc<Hub>, Arc<Asked>) {
    let (hub, asked) = hub_with_environment(dir, ephemeral_env(), vec![described()]);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    (hub, asked)
}

/// Ready, with nothing of it in this hub's memory.
fn made_by_an_earlier_hub(hub: &Hub) -> Workspace {
    let workspace = Workspace { path: Some("/ws/old".into()), ..fixtures::workspace("old") };
    let source = RepoSource::Clone { url: remote_url().as_str().to_owned() };
    let placement = WorkspacePlacement { source, environment: ephemeral_env() };
    hub.store.insert_workspace(&workspace, &placement, None).unwrap().unwrap();
    workspace
}

/// Waits for the setup making it starts, which a restore's own setup would otherwise find still running.
async fn set_up(hub: &Arc<Hub>, name: &str) -> Workspace {
    let made = hub.workspace_create("r".into(), Some(name.into()), None, None).await.unwrap();
    hub.setups_finished().await;
    made
}

#[tokio::test]
async fn ephemeral_archive_persists_bundle_before_destroy_and_restore_sends_exact_payload() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());

    let made = set_up(&hub, "birch").await;
    let meta_file = dir.path().join("bundles").join(format!("{}.json", made.id));
    let bundle_file = dir.path().join("bundles").join(format!("{}.bundle", made.id));
    let (meta_seen, bundle_seen) = (meta_file.clone(), bundle_file.clone());
    asked.provider.on_destroy(move |_| {
        assert!(meta_seen.exists(), "metadata commit marker must exist before destroy starts");
        assert!(bundle_seen.exists(), "raw bundle must exist before destroy starts");
    });

    let archived = hub.workspace_archive(made.id.clone(), false).await.unwrap();
    assert_eq!(archived.status, WorkspaceStatus::Archived);
    assert_eq!(asked.provider.instances_destroyed(), 1);
    assert!(hub.store.recorded_instance(&made.instance_id).unwrap().is_none());
    assert_eq!(std::fs::read(&bundle_file).unwrap(), b"BODY");
    let captures: Vec<_> = asked.requests::<CaptureArchive>().iter().map(|asked| asked.force).collect();
    assert_eq!(captures, [false]);

    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();
    assert_eq!(restored.status, WorkspaceStatus::Ready);
    assert_eq!(asked.provider.instances_created(), 2);
    assert!(!meta_file.exists(), "metadata removed once Ready commits");
    assert!(!bundle_file.exists(), "raw bundle removed once Ready commits");
    assert_eq!(asked.worker(&made.id).unpacked(), [sample_archived()]);
}

#[tokio::test]
async fn metadata_from_before_archives_kept_tracking_restores_without_an_upstream() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_ephemeral(dir.path());
    let bundles = dir.path().join("bundles");
    std::fs::create_dir_all(&bundles).unwrap();
    std::fs::write(bundles.join("old.json"), r#"{"branches":[{"name":"birch/start","commit":"c0ffee"}]}"#).unwrap();

    let archived = hub.load_archived_git(&"old".into()).await.unwrap().unwrap();
    assert_eq!(
        archived.branches,
        [ArchivedBranch { name: "birch/start".into(), commit: "c0ffee".into(), origin_branch: None }]
    );
}

#[tokio::test]
async fn restoring_an_older_builds_archived_ephemeral_workspace_without_bundle_restores_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());

    let made = set_up(&hub, "birch").await;
    // As a workspace archived by an older build: Archived in SQLite, instance still Ready, no bundle.
    left_archived(&hub, &made.id);
    assert_eq!(hub.store.recorded_instance(&made.instance_id).unwrap().unwrap().stage, InstanceStage::Ready);

    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();
    assert_eq!(restored.status, WorkspaceStatus::Ready);
    assert_eq!(asked.provider.instances_destroyed(), 0, "must not destroy the only copy of an older build's workspace");
    assert_eq!(asked.provider.instances_created(), 1, "reuses the existing Ready instance");
    assert!(asked.requests::<RestoreWorkspace>()[0].archived.is_none());
}

#[tokio::test]
async fn hub_checkout_on_ephemeral_provider_never_captures_or_destroys_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let env = WorkerEnvironment { clones: ClonePersistence::Ephemeral, ..WorkerEnvironment::HUB_MACHINE };
    let (hub, asked) = hub_with_environment(dir.path(), env, vec![described()]);

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    hub.workspace_archive(made.id.clone(), false).await.unwrap();
    assert_eq!(asked.provider.instances_destroyed(), 0, "hub checkout workspaces aren't destroyed on archive");
    assert!(asked.requests::<CaptureArchive>().is_empty());
    assert!(!hub.has_archived_git(&made.id).await);
}

#[tokio::test]
async fn dirty_worktree_and_oversized_bundle_report_both_losses_together_before_removing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());
    asked.on(|_: &GitStatus| {
        let dirty = GitFile { path: "dirty.txt".into(), status: "M".into(), orig_path: None };
        Some(Ok(model::GitStatus { files: vec![dirty], ..Default::default() }))
    });
    asked.on(|asked: &CaptureArchive| {
        let over = "archived commits are 200 MiB, over the 128 MiB limit";
        (!asked.force).then(|| Err(ApiError::new(ErrorCode::NeedsForce, over)))
    });

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let err = hub.workspace_archive(made.id.clone(), false).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::NeedsForce);
    assert!(err.message.contains("uncommitted"), "dirty loss reported: {}", err.message);
    assert!(err.message.contains("128 MiB"), "bundle size loss reported together: {}", err.message);
    assert!(asked.requests::<RemoveWorkspace>().is_empty());
    assert_eq!(asked.provider.instances_destroyed(), 0);
}

#[tokio::test]
async fn capture_failure_leaves_worktree_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());
    asked.on(|_: &CaptureArchive| Some(Err(ApiError::new(ErrorCode::Worker, "the disk is full"))));

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let err = hub.workspace_archive(made.id.clone(), false).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Worker);
    assert_eq!(hub.store.get_workspace(&made.id).unwrap().status, WorkspaceStatus::Ready);
    assert!(asked.requests::<RemoveWorkspace>().is_empty());
    assert_eq!(asked.provider.instances_destroyed(), 0);
}

#[tokio::test]
async fn transient_destroy_failure_still_archives_and_restore_destroys_before_recreating() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());

    let made = set_up(&hub, "birch").await;
    asked.provider.fail_destroys(true);

    let archived = hub.workspace_archive(made.id.clone(), false).await.unwrap();
    assert_eq!(archived.status, WorkspaceStatus::Archived);
    let recorded = hub.store.recorded_instance(&made.instance_id).unwrap().expect("left Destroying");
    assert_eq!(recorded.stage, InstanceStage::Destroying);
    assert!(hub.has_archived_git(&made.id).await);

    asked.provider.fail_destroys(false);
    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();
    assert_eq!(restored.status, WorkspaceStatus::Ready);
    assert_eq!(asked.provider.instances_destroyed(), 2);
    assert_eq!(asked.provider.instances_created(), 2);
    assert!(!hub.has_archived_git(&made.id).await);
}

#[tokio::test]
async fn failed_ephemeral_restore_destroys_fresh_instance_and_keeps_bundle_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());
    asked.on(|_: &RestoreWorkspace| Some(Err(ApiError::new(ErrorCode::Worker, "clone failed"))));

    let made = set_up(&hub, "birch").await;
    hub.workspace_archive(made.id.clone(), false).await.unwrap();

    let err = hub.workspace_restore(made.id.clone()).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Worker);
    assert_eq!(hub.store.get_workspace(&made.id).unwrap().status, WorkspaceStatus::Archived);
    assert_eq!(asked.provider.instances_destroyed(), 2);
    assert!(hub.has_archived_git(&made.id).await, "bundle kept on disk for retry");

    asked.on(|_: &RestoreWorkspace| None);
    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();
    assert_eq!(restored.status, WorkspaceStatus::Ready);
    assert!(!hub.has_archived_git(&made.id).await);
}

#[tokio::test]
async fn an_archive_left_partway_keeps_the_saved_branches_only_if_the_worktree_has_gone() {
    for there in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_ephemeral(dir.path());
        let made = made_by_an_earlier_hub(&hub);
        hub.save_archived_git(&made.id, &sample_archived()).await.unwrap();
        left_moving(&hub, &made.id, Move::Archive);
        asked.on(move |_: &WorktreeThere| Some(Ok(there)));

        hub.clone().recover_workspaces().await;

        let status = if there { WorkspaceStatus::Ready } else { WorkspaceStatus::Archived };
        assert_eq!(hub.workspace(&made.id).await.unwrap().status, status);
        assert_eq!(hub.has_archived_git(&made.id).await, !there);
        assert_eq!(asked.provider.instances_destroyed(), usize::from(!there));
    }
}

#[tokio::test]
async fn a_restore_left_before_its_machine_was_ready_removes_the_machine_and_keeps_the_saved_branches() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_ephemeral(dir.path());
    let made = made_by_an_earlier_hub(&hub);
    hub.save_archived_git(&made.id, &sample_archived()).await.unwrap();
    left_archived(&hub, &made.id);
    left_moving(&hub, &made.id, Move::Restore);
    hub.store.instance_destroyed(&made.instance_id).unwrap();
    hub.store.instance_creating(&made.instance_id, &made.provider).unwrap();

    hub.clone().recover_workspaces().await;

    assert_eq!(hub.workspace(&made.id).await.unwrap().status, WorkspaceStatus::Archived);
    assert_eq!(asked.provider.instances_destroyed(), 1);
    assert!(hub.has_archived_git(&made.id).await);
}

#[tokio::test]
async fn tidy_bundles_cleans_stale_json_and_raw_bundles_while_keeping_archived_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_ephemeral(dir.path());

    let archived = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    hub.workspace_archive(archived.id.clone(), false).await.unwrap();
    let ready = hub.workspace_create("r".into(), Some("cedar".into()), None, None).await.unwrap();
    hub.save_archived_git(&ready.id, &sample_archived()).await.unwrap();
    let bundles_dir = dir.path().join("bundles");
    std::fs::write(bundles_dir.join("orphan.json"), b"{}").unwrap();
    std::fs::write(bundles_dir.join("orphan.bundle"), b"x").unwrap();
    std::fs::write(bundles_dir.join(".partial.tmp"), b"x").unwrap();

    // A file newer than tidy's cutoff (written by a concurrent archive) must be spared.
    hub.tidy_bundles_at(std::time::SystemTime::now() - std::time::Duration::from_secs(60)).await;
    assert!(bundles_dir.join("orphan.json").exists(), "files newer than tidy start are spared");

    hub.tidy_bundles_at(std::time::SystemTime::now() + std::time::Duration::from_secs(60)).await;

    assert!(bundles_dir.join(format!("{}.json", archived.id)).exists());
    assert!(bundles_dir.join(format!("{}.bundle", archived.id)).exists());
    assert!(!bundles_dir.join(format!("{}.json", ready.id)).exists());
    assert!(!bundles_dir.join(format!("{}.bundle", ready.id)).exists());
    assert!(!bundles_dir.join("orphan.json").exists());
    assert!(!bundles_dir.join("orphan.bundle").exists());
    assert!(!bundles_dir.join(".partial.tmp").exists());
}

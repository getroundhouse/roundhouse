use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::model::{Branch, Branches, CommitId, Head, InstanceId, ProviderName, RepoUrl, WorkspaceStatus};
use protocol::worker::{
    BaseImagePrepared, PrepareBaseImage, PrepareWorkspace, RepoSource, WorkerRequest, WorkerResponse, WorkspaceReady,
};

use super::Ages;
use super::renewing::due;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{TIMEOUT, hub_keeping_base_images};
use crate::store::BaseImage;

pub(super) fn remote_url() -> RepoUrl {
    RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap()
}

/// The image a new workspace of the project is a copy of.
pub(super) fn current(hub: &Hub, provider: &ProviderName) -> Option<InstanceId> {
    hub.store.current_base_image(&"r".into(), provider).unwrap().map(|image| image.id)
}

pub(super) fn prepared(request: &WorkerRequest) -> Option<PrepareBaseImage> {
    let WorkerRequest::PrepareBaseImage(preparing) = request else { return None };
    Some(preparing.clone())
}

#[tokio::test]
async fn the_image_and_its_first_workspace_receive_the_project_account() {
    use protocol::worker::GithubCredential;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    let remote = asked.offer_second(&hub);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    crate::hub::tests::reading_as_ada(&hub);
    let grace = crate::hub::tests::connect_github(&hub, 8, "grace", "g-token");
    let project = hub.store.get_project(&"r".into()).unwrap();
    hub.project_github_set(protocol::client::github_accounts::ProjectGithubSet {
        project: project.id,
        expected: project.rev,
        account: Some(grace),
        apply_to: vec![],
    })
    .await
    .unwrap();
    let request = crate::hub::workspaces::WorkspaceToMake {
        section: None,
        project_id: "r".into(),
        repository_id: None,
        name: Some("birch".into()),
        base_ref: None,
        client_request_id: None,
        provider: Some("second".into()),
    };
    let workspace = hub.make_workspace_on(request, None).await.unwrap();
    let images = remote.base_images_made();
    assert_eq!(images.len(), 1);
    for id in [&images[0], &workspace.instance_id] {
        assert!(matches!(asked.credentials(id).as_slice(), [GithubCredential::Account(login)]
            if login.token == protocol::model::GithubToken::new("g-token")));
    }
}

#[tokio::test]
async fn a_project_s_first_workspace_waits_for_its_image_and_each_one_is_a_copy_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    let url = remote_url();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&url)).unwrap();

    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();

    let images = asked.base_images_made();
    let [image] = images.as_slice() else { panic!("one image was to be made, and these were: {images:?}") };
    let expected = [
        (image.clone(), None),
        (first.instance_id.clone(), Some(image.clone())),
        (second.instance_id.clone(), Some(image.clone())),
    ];
    assert_eq!(asked.instances_made(), expected, "the image's machine, then a copy of it for each workspace");
    let preparing = asked.requests(prepared);
    let [preparing] = preparing.as_slice() else { panic!("one machine was to be set up: {preparing:?}") };
    let source = RepoSource::Clone { url: url.as_str().to_owned() };
    assert_eq!((preparing.repo_name.as_str(), &preparing.source, &preparing.script), ("repo", &source, &None));
    assert_eq!(current(&hub, &first.provider).as_ref(), Some(image));
}

pub(super) fn add_api(hub: &Hub, remote: bool) {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    use protocol::model::{Linking, RepoLink, RepoOrigin, Repository, Rev};
    let plan = ProjectAdd {
        client_request_id: "api".into(),
        project: AddTo::Existing { id: "r".into() },
        repositories: vec![RepositoryChoice::Folder { path: "/api".into() }],
        clones: None,
    };
    let (origin, link) = if remote {
        let url = RepoUrl::try_from("https://example.invalid/org/api.git".to_owned()).unwrap();
        (
            RepoOrigin::Linked { path: "/api".into(), url: url.clone() },
            Linking::Linked { link: RepoLink::Plain { url } },
        )
    } else {
        (RepoOrigin::Checkout { path: "/api".into() }, Linking::NoAddress)
    };
    let api = Repository {
        detached: false,
        id: "api".into(),
        project_id: "r".into(),
        name: "api".into(),
        short_name: None,
        origin,
        link,
        rev: Rev::default(),
    };
    hub.store.finish_project(&plan, &"r".into(), &[api], &std::collections::BTreeMap::new()).unwrap();
}

#[tokio::test]
async fn one_image_holds_both_repositories_and_renewal_compares_the_selected_repository() {
    let dir = tempfile::tempdir().unwrap();
    let ages = Ages { behind: Duration::ZERO, ..Ages::DEFAULT };
    let (hub, asked) = hub_keeping_base_images(dir.path(), ages, |request| {
        if let Some(repo) = prepared(request) {
            let commit = if repo.repo_name == "api" { "bbb" } else { "aaa" };
            let warnings = if repo.repo_name == "api" { vec![] } else { vec!["couldn't download codex".into()] };
            let at =
                BaseImagePrepared { warnings, code: Some(0), base_ref: "origin/main".into(), commit: commit.into() };
            return Some(Ok(WorkerResponse::BaseImagePrepared(at)));
        }
        let WorkerRequest::PrepareWorkspace(prepare) = request else { return None };
        Some(Ok(ready_at(prepare, if prepare.workspace_name == "birch" { "bbb" } else { "ccc" })))
    });
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    add_api(&hub, true);
    let make = |name: &str| hub.make_workspace("r".into(), Some("api".into()), Some(name.into()), None, None, None);
    let first = make("birch").await.unwrap();
    assert!(!building(&hub, &first.provider));
    let image = hub.store.current_base_image(&first.project_id, &first.provider).unwrap().unwrap();
    let output = hub.store.image_log(&first.project_id, &image.id).unwrap();
    assert!(output.contains("Warning: couldn't download codex"), "{output}");
    assert_eq!(image.commits, [("repo-r".into(), "aaa".into()), ("api".into(), "bbb".into())].into());
    assert_eq!(asked.instances_made(), [(image.id.clone(), None), (first.instance_id, Some(image.id))]);
    let repos = asked.requests(prepared);
    assert_eq!(repos.iter().map(|p| p.repo_name.as_str()).collect::<Vec<_>>(), ["repo", "api"]);
    assert_eq!(repos[1].source, RepoSource::Clone { url: "https://example.invalid/org/api.git".into() });

    make("rowan").await.unwrap();
    built(&hub, &first.provider).await;
    assert_eq!(asked.base_images_made().len(), 2);
}

#[tokio::test]
async fn a_local_only_addition_rules_out_a_separate_filesystem_even_with_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let before = asked.instances_made();
    add_api(&hub, false);

    let refused = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert!(refused.message.contains("api has no address"), "{refused:?}");
    assert_eq!(asked.instances_made(), before);
}

#[tokio::test]
async fn a_workspace_isn_t_made_where_its_project_s_image_can_t_be_built_and_the_image_s_machine_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |request| {
        let failed = BaseImagePrepared {
            warnings: vec![],
            code: Some(3),
            base_ref: "origin/main".into(),
            commit: "abc123".into(),
        };
        prepared(request).filter(|p| p.repo_name == "api").map(|_| Ok(WorkerResponse::BaseImagePrepared(failed)))
    });
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    add_api(&hub, true);
    let before = hub.store.recorded_instances().unwrap();

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await;

    let refused = made.expect_err("a workspace was made with no image to copy");
    assert_eq!(asked.requests(prepared).len(), 2);
    assert_eq!(refused.code, ErrorCode::Worker, "{refused:?}");
    assert!(refused.message.contains("api exited with 3"), "{refused:?}");
    assert!(asked.base_images_made().is_empty(), "a machine whose script failed was kept as an image");
    let after = hub.store.recorded_instances().unwrap();
    assert_eq!(after, before, "the image's machine and the workspace's are both gone");
    assert_eq!(current(&hub, &ProviderName::from(ProviderName::LOCAL)), None);
}

#[tokio::test]
async fn a_workspace_put_back_from_its_archive_is_a_copy_of_its_project_s_image_too() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    hub.workspace_archive(made.id.clone(), false).await.unwrap();

    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();

    assert_eq!(restored.status, WorkspaceStatus::Ready);
    let images = asked.base_images_made();
    let [image] = images.as_slice() else { panic!("one image was to be made, and these were: {images:?}") };
    let copy = (made.instance_id.clone(), Some(image.clone()));
    assert_eq!(asked.instances_made(), [(image.clone(), None), copy.clone(), copy], "made again from the same image");
}

/// Waits for the build of another image, which a workspace's making started, to end.
pub(super) async fn built(hub: &Hub, provider: &ProviderName) {
    let gate = hub.base_image_gates.of(&"r".into(), provider);
    waiting::task::until(TIMEOUT, "the build of another image to end", || gate.try_lock().is_ok()).await;
}

/// Whether a build is under way. One that making a workspace started can have ended by the time this is read, so
/// it shows that one is still going, and not that one was started.
fn building(hub: &Hub, provider: &ProviderName) -> bool {
    hub.base_image_gates.of(&"r".into(), provider).try_lock().is_err()
}

#[test]
fn an_image_is_due_another_a_day_old_where_the_default_branch_moved_and_a_week_old_whatever_changed() {
    const HOUR: i64 = 3_600_000;
    let repo = protocol::model::RepositoryId::from("r");
    let image = BaseImage { id: "image".into(), commits: [(repo.clone(), "aaa".into())].into(), built_at_ms: 0 };
    let (same, moved) = (CommitId::from("aaa"), CommitId::from("bbb"));
    let due_at = |hours: i64, tip: Option<&CommitId>, failed_at: Option<i64>| {
        due(&image, tip.map(|tip| (&repo, tip)), failed_at.map(|at| at * HOUR), hours * HOUR, Ages::DEFAULT)
    };

    assert!(!due(&image, Some((&"later".into(), &moved)), None, 24 * HOUR, Ages::DEFAULT), "added since the build");
    assert!(!due_at(23, Some(&moved), None), "under a day old");
    assert!(due_at(24, Some(&moved), None), "a day old, and the default branch has moved");
    assert!(!due_at(6 * 24, Some(&same), None), "the default branch is where it was");
    assert!(!due_at(6 * 24, None, None), "nobody says where the default branch is");
    assert!(due_at(7 * 24, Some(&same), None), "a week old");
    assert!(!due_at(8 * 24, None, Some(7 * 24 + 1)), "a build of another failed within the day");
    assert!(due_at(8 * 24 + 1, None, Some(7 * 24 + 1)), "a day after that build failed");
}

#[tokio::test]
async fn a_workspace_made_from_an_old_image_has_another_built_apart_and_its_project_keeps_the_newest_two() {
    let dir = tempfile::tempdir().unwrap();
    let any_is_old = Ages { old: Duration::ZERO, ..Ages::DEFAULT };
    let (hub, asked) = hub_keeping_base_images(dir.path(), any_is_old, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();

    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    built(&hub, &first.provider).await;
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    built(&hub, &first.provider).await;

    let images = asked.base_images_made();
    let [oldest, before, newest] = images.as_slice() else { panic!("three were to be built: {images:?}") };
    let expected = [
        (oldest.clone(), None),
        (first.instance_id.clone(), Some(oldest.clone())),
        (before.clone(), None),
        (second.instance_id.clone(), Some(before.clone())),
        (newest.clone(), None),
    ];
    assert_eq!(asked.instances_made(), expected, "each workspace a copy of the newest there was as it was made");
    assert_eq!(current(&hub, &first.provider).as_ref(), Some(newest));
    assert!(hub.store.recorded_instance(oldest).unwrap().is_none(), "the oldest of three is destroyed");
    assert!(hub.store.recorded_instance(before).unwrap().is_some(), "the one before the newest is kept");
    assert_eq!(asked.instances_destroyed(), 1);
}

#[tokio::test]
async fn an_image_that_can_t_be_built_again_leaves_the_one_there_is_and_isn_t_tried_for_the_next_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let any_is_old = Ages { old: Duration::ZERO, ..Ages::DEFAULT };
    let builds = Arc::new(AtomicUsize::new(0));
    let (hub, asked) = hub_keeping_base_images(dir.path(), any_is_old, move |request| {
        let failed = BaseImagePrepared {
            warnings: vec![],
            code: Some(3),
            base_ref: "origin/main".into(),
            commit: "abc123".into(),
        };
        // Every build but the project's first fails.
        let later = prepared(request).is_some() && builds.fetch_add(1, Ordering::SeqCst) > 0;
        later.then_some(Ok(WorkerResponse::BaseImagePrepared(failed)))
    });
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();

    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    built(&hub, &first.provider).await;
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    let tried_again = building(&hub, &first.provider);

    let images = asked.base_images_made();
    let [image] = images.as_slice() else { panic!("only the first was to be kept as an image: {images:?}") };
    assert_eq!(current(&hub, &first.provider).as_ref(), Some(image));
    let made = asked.instances_made();
    assert_eq!(made.len(), 4, "the image, a workspace, the build that failed, and a workspace: {made:?}");
    assert_eq!(made[3], (second.instance_id.clone(), Some(image.clone())), "a copy of the image the project has");
    assert_eq!(asked.instances_destroyed(), 1, "the machine of the build that failed goes");
    assert!(!tried_again, "a build that failed is tried again for the next workspace made");
}

/// What a worker says of a workspace it made, on a branch at `tip`.
fn ready_at(prepare: &PrepareWorkspace, tip: &str) -> WorkerResponse {
    let on = Branch { name: prepare.branch.clone(), tip: tip.into(), upstream: None };
    WorkerResponse::WorkspaceReady(WorkspaceReady {
        path: format!("/ws/{}", prepare.workspace_name),
        branch: prepare.branch.clone(),
        base_ref: "origin/main".into(),
        warnings: Vec::new(),
        branches: Some(Branches { head: Head::Branch { name: prepare.branch.clone() }, had: vec![on] }),
    })
}

#[tokio::test]
async fn a_workspace_that_starts_past_the_commit_of_a_day_old_image_has_another_built_and_one_at_it_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let any_is_a_day_old = Ages { behind: Duration::ZERO, ..Ages::DEFAULT };
    let (hub, asked) = hub_keeping_base_images(dir.path(), any_is_a_day_old, |request| {
        if prepared(request).is_some() {
            let at = BaseImagePrepared {
                warnings: vec![],
                code: Some(0),
                base_ref: "origin/main".into(),
                commit: "aaa".into(),
            };
            return Some(Ok(WorkerResponse::BaseImagePrepared(at)));
        }
        let WorkerRequest::PrepareWorkspace(prepare) = request else { return None };
        // The default branch moves on once `birch` is made.
        Some(Ok(ready_at(prepare, if prepare.workspace_name == "birch" { "aaa" } else { "bbb" })))
    });
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();

    // A build that making a workspace starts holds the gate from before `workspace_create` returns until it ends.
    // The worker answers at once, so it can have ended by then, and what was built is counted once none is under way.
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    built(&hub, &first.provider).await;
    let for_one_at_it = asked.base_images_made().len();
    hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    built(&hub, &first.provider).await;
    let for_one_past_it = asked.base_images_made().len();

    assert_eq!(for_one_at_it, 1, "an image at the default branch's newest commit was built again");
    assert_eq!(for_one_past_it, 2, "an image the default branch has moved on from wasn't built again");
}

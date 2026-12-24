use std::fs;
use std::path::{Path, PathBuf};

use hub::{GithubAnswer, GithubRepositories, GithubScript, GithubStandIn};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::github_repositories::GithubRepositoryList;
use protocol::client::projects::ProjectsClient;
use protocol::client::providers::{LocalStorage, ProvidersClient, StorageOutcome};
use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::model::{GithubToken, ProjectId, WorkspaceStatus};
use protocol::testing::ENV_TEST_GITHUB_API;

use crate::support::gh::{LOGGED_IN_AS, LOGGED_IN_WITH};
use crate::support::{TestDaemon, git, wait_for_setup, wait_for_turn_end};

fn read(hub: &client_core::Hub) -> LocalStorage {
    hub.send(|api: ProvidersClient| api.storage()).wait().unwrap()
}

fn change(hub: &client_core::Hub, folder: &str, expected: u64) -> StorageOutcome {
    hub.send(|api: ProvidersClient| api.change_storage(folder.to_owned(), expected)).wait().unwrap()
}

fn save(hub: &client_core::Hub, path: &Path, expected: u64) -> LocalStorage {
    let outcome = change(hub, path.to_str().unwrap(), expected);
    let StorageOutcome::Saved(saved) = outcome else { panic!("{outcome:?}") };
    assert_eq!(Path::new(&saved.folder), path);
    saved
}

#[test]
fn local_storage_is_checked_on_the_hub_and_a_missing_drive_never_falls_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let app = daemon.hub();
    let hub = app.hub();
    let first = read(hub);
    assert_eq!(Path::new(&first.default_folder), daemon.path("workspaces").parent().unwrap());
    let disk = daemon.path("external");
    fs::create_dir(&disk).unwrap();
    let root = disk.join("Local files");
    let saved = save(hub, &root, first.revision);
    for bad in ["relative".to_owned(), daemon.path("repo/.git/HEAD").to_str().unwrap().to_owned()] {
        assert!(matches!(change(hub, &bad, saved.revision), StorageOutcome::Refused(_)));
    }
    let stale = change(hub, &first.default_folder, first.revision);
    assert_eq!(stale, StorageOutcome::Changed(saved.clone()));
    assert_eq!(read(hub), saved);
    let project = test_hub::add_checkout(&client, &daemon.repo());
    fs::rename(&disk, daemon.path("away")).unwrap();
    assert!(read(hub).problem.is_some());
    assert!(test_hub::create_workspace(&client, &project.id).is_err());
    assert!(!disk.exists());
    fs::rename(daemon.path("away"), &disk).unwrap();
    assert_eq!(read(hub), saved);
    // A checkout never needs the managed clones directory.
    fs::remove_dir(root.join("clones")).unwrap();
    let (workspace, session) = daemon.workspace(&client);
    let tree = Path::new(workspace.path.as_deref().unwrap());
    assert!(tree.starts_with(root.join("workspaces")));
    assert!(!root.join("clones").exists());
    client.session_prompt(&session.id, "tool:echo $TMPDIR > scratch; say:done", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    let scratch = fs::read_to_string(tree.join("scratch")).unwrap();
    let temporary = Path::new(scratch.trim());
    assert!(temporary.starts_with(root.join("tmp").canonicalize().unwrap()));
    assert!(temporary.is_dir());
    fs::remove_file(tree.join("scratch")).unwrap();
    let reset = save(hub, Path::new(&first.default_folder), saved.revision);
    assert_eq!(reset.folder, reset.default_folder);
    assert_eq!(client.workspace_archive(&workspace.id, false).unwrap().status, WorkspaceStatus::Archived);
    assert!(!temporary.exists());
    let restored = client.workspace_restore(&workspace.id).unwrap();
    assert_eq!(restored.path, workspace.path);
    assert!(tree.is_dir());
    let next = test_hub::create_workspace(&client, &project.id).unwrap();
    assert!(Path::new(&next.path.unwrap()).starts_with(daemon.path("workspaces")));
}

fn clone_of(worktree: &Path) -> PathBuf {
    let path = git(worktree, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    Path::new(&path).canonicalize().unwrap()
}

fn add_the_listed_repository(client: &client_core::Connection) -> ProjectId {
    let search = GithubRepositoryList { search: "project".into(), after: None };
    let listed = client.send(|api: ProjectsClient| api.github_repositories(search)).wait().unwrap();
    let plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Project".into() },
        repositories: vec![RepositoryChoice::Github { id: listed.into_result().unwrap().repositories[0].id.clone() }],
        clones: None,
    };
    test_hub::add_project(client, plan).unwrap().added.unwrap()
}

#[test]
fn only_a_finished_clone_keeps_its_drive_across_storage_changes_and_restarts() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let repositories = GithubRepositories::default();
    repositories.set("R_project", "example/project");
    let users = vec![(LOGGED_IN_WITH, GithubAnswer::user(1, LOGGED_IN_AS, None))];
    let script = GithubScript { users, repositories: Some(repositories.clone()), ..GithubScript::default() };
    let github = runtime.block_on(GithubStandIn::with(script));
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    let served = daemon.path("served.git");
    git(&daemon.repo(), &["clone", "--bare", daemon.repo().to_str().unwrap(), served.to_str().unwrap()]);
    repositories.serve_at("R_project", &format!("file://{}", served.display()));
    daemon.start_hub();
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(LOGGED_IN_WITH), id: None }).unwrap();
    let project = add_the_listed_repository(&client);
    let app = daemon.hub();
    let failed = daemon.path("first-drive");
    let attempt = save(app.hub(), &failed, 0);
    fs::rename(&served, daemon.path("offline.git")).unwrap();
    assert!(test_hub::create_workspace(&client, &project).is_err());
    assert_eq!(fs::read_dir(failed.join("clones")).unwrap().count(), 1, "the worker tried to clone");
    fs::rename(daemon.path("offline.git"), served).unwrap();
    fs::rename(failed, daemon.path("disconnected")).unwrap();

    let drive = daemon.path("drive");
    let saved = save(app.hub(), &drive, attempt.revision);
    let first = test_hub::create_workspace(&client, &project).unwrap();
    wait_for_setup(&client, &first.id);
    let tree = Path::new(first.path.as_deref().unwrap());
    let original = clone_of(tree);
    assert!(original.starts_with(drive.join("clones").canonicalize().unwrap()));
    client.workspace_archive(&first.id, false).unwrap();
    let next = save(app.hub(), &daemon.path("other"), saved.revision);
    drop(app);
    daemon.restart_hub();
    assert_eq!(read(daemon.hub().hub()), next);
    let client = daemon.client();
    let away = daemon.path("unplugged");
    fs::rename(&drive, &away).unwrap();
    assert!(client.workspace_restore(&first.id).is_err());
    assert!(test_hub::create_workspace(&client, &project).is_err());
    assert!(!drive.exists());
    assert_eq!(fs::read_dir(daemon.path("other/clones")).unwrap().count(), 0);
    fs::rename(away, &drive).unwrap();
    fs::remove_dir(daemon.path("other/clones")).unwrap();
    let second = test_hub::create_workspace(&client, &project).unwrap();
    let new_tree = Path::new(second.path.as_deref().unwrap());
    assert!(new_tree.starts_with(daemon.path("other/workspaces")));
    assert_eq!(clone_of(new_tree), original);
    assert_eq!(client.workspace_restore(&first.id).unwrap().path, first.path);
    assert_eq!(clone_of(tree), original);
}

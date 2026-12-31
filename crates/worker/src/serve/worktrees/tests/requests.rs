use std::future::ready;
use std::path::Path;

use protocol::client::ErrorCode;
use protocol::worker::setup::{SetupOutcome, SetupWorkspace};
use protocol::worker::{
    ArchiveScript, CaptureArchive, NamesGitHas, PrepareBaseImage, PrepareWorkspace, RemoveWorkspace, RepoSource,
    RestoreWorkspace, WorktreeFolder,
};

use super::super::{capture_archive, names_git_has, prepare, remove, restore};
use super::support::{config, served, state};
use crate::git::tests::{cloned, new_repo, run};
use crate::serve::State;
use crate::serve::scripts::{prepare_base_image, run_archive_script, run_image};
use crate::serve::v8::SetupRuns;

/// A repository for the worker to clone, under the folder it keeps everything in.
fn remote(dir: &Path) -> RepoSource {
    let remote = dir.join("remote.git");
    run(dir, &["clone", "-q", "--bare", new_repo(dir).to_str().unwrap(), remote.to_str().unwrap()]);
    RepoSource::Clone { url: remote.to_string_lossy().into_owned() }
}

fn alder(source: &RepoSource, folder: WorktreeFolder) -> PrepareWorkspace {
    PrepareWorkspace {
        repo_name: "repo".into(),
        source: source.clone(),
        workspace_name: "alder".into(),
        branch: "alder/start".into(),
        base_ref: None,
        folder,
    }
}

fn log(state: &State) -> String {
    std::fs::read_to_string(crate::setup::setup_log_path(&state.config.state_dir)).unwrap()
}

#[tokio::test]
async fn naming_the_default_branch_in_a_managed_clone_fetches_it_and_keeps_the_remote_as_the_base() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(config(dir.path()));
    let origin = new_repo(dir.path());
    let source = RepoSource::ProjectClone { project_id: "p".into(), url: origin.to_string_lossy().into_owned() };
    let repo = state.clones.made_for(&state.given(), &source).await.unwrap();
    let first = run(&repo, &["rev-parse", "origin/main"]);
    run(&repo, &["branch", "main", "origin/main"]);
    run(&repo, &["branch", "topic", "origin/main"]);

    for (name, base, expected) in [
        ("alder", "main", "origin/main"),
        ("birch", "origin/main", "origin/main"),
        ("cedar", "refs/heads/main", "refs/heads/main"),
        ("dogwood", "topic", "topic"),
        ("elm", first.as_str(), first.as_str()),
    ] {
        run(&origin, &["commit", "-q", "--allow-empty", "-m", name]);
        let latest = run(&origin, &["rev-parse", "HEAD"]);
        let asked = PrepareWorkspace {
            workspace_name: name.into(),
            branch: format!("{name}/start").into(),
            base_ref: Some(base.into()),
            ..alder(&source, WorktreeFolder::Workspace)
        };
        let made = prepare(&state, asked).await.unwrap();

        assert!(made.warnings.is_empty(), "{:?}", made.warnings);
        assert_eq!(made.base_ref, expected, "from {base}");
        let start = if expected == "origin/main" { &latest } else { &first };
        assert_eq!(&run(Path::new(&made.path), &["rev-parse", "HEAD"]), start, "from {base}");
    }
    assert_eq!(run(&repo, &["rev-parse", "main"]), first);
}

#[tokio::test]
async fn naming_the_default_branch_in_a_fresh_clone_needs_no_local_branch() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(config(dir.path()));
    let origin = new_repo(dir.path());
    run(&origin, &["branch", "-m", "trunk"]);
    let source = RepoSource::Clone { url: origin.to_string_lossy().into_owned() };
    let asked = PrepareWorkspace { base_ref: Some("trunk".into()), ..alder(&source, WorktreeFolder::Repository) };

    let made = prepare(&state, asked).await.unwrap();

    assert_eq!(made.base_ref, "origin/trunk");
    assert_eq!(run(Path::new(&made.path), &["branch", "--list", "trunk"]), "");
}

#[tokio::test]
async fn a_default_branch_that_looks_like_a_git_option_is_refused_with_or_without_origin() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(config(dir.path()));
    let source = remote(dir.path());
    let repo = state.clones.made_for(&state.given(), &source).await.unwrap();
    run(&repo, &["update-ref", "refs/remotes/origin/-topic", "origin/main"]);
    run(&repo, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/-topic"]);

    for base in ["-topic", "origin/-topic"] {
        let asked = PrepareWorkspace { base_ref: Some(base.into()), ..alder(&source, WorktreeFolder::Workspace) };
        let made = prepare(&state, asked).await;

        assert_eq!(made.err().map(|e| e.code), Some(ErrorCode::InvalidRequest), "from {base}");
    }
}

#[tokio::test]
async fn naming_the_default_branch_in_your_own_checkout_includes_unpublished_commits() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(config(dir.path()));
    let (_, checkout) = cloned(dir.path());
    run(&checkout, &["commit", "-q", "--allow-empty", "-m", "unpublished"]);
    let local = run(&checkout, &["rev-parse", "HEAD"]);
    let source = RepoSource::Checkout { path: checkout.to_string_lossy().into_owned() };
    let asked = PrepareWorkspace { base_ref: Some("main".into()), ..alder(&source, WorktreeFolder::Workspace) };

    let made = prepare(&state, asked).await.unwrap();

    assert_eq!(made.base_ref, "main");
    assert_eq!(run(Path::new(&made.path), &["rev-parse", "HEAD"]), local);
}

#[tokio::test]
async fn project_scripts_override_the_repository_one_at_a_time_and_receive_the_workspace_environment() {
    let served = served().await;
    let worktree = Path::new(&served.own);
    std::fs::create_dir_all(worktree.join(".conductor")).unwrap();
    std::fs::write(
        worktree.join(".conductor/settings.toml"),
        r#"[scripts]
setup = "echo repo-setup >> ran"
archive = "echo repo-archive >> ran"
"#,
    )
    .unwrap();
    let env = vec![("ROUNDHOUSE_PROJECT_NAME".to_owned(), "birch".to_owned())];

    for override_setup in [true, false] {
        let setup = SetupWorkspace {
            source: served.source.clone(),
            path: served.own.clone(),
            env: env.clone(),
            script: override_setup.then(|| "echo setup-$ROUNDHOUSE_PROJECT_NAME >> ran".into()),
        };
        let archive = (!override_setup).then_some("echo archive-$ROUNDHOUSE_PROJECT_NAME >> ran");
        let archive = ArchiveScript { env: env.clone(), ..served.archiving(archive) };
        assert_eq!(SetupRuns::run_to_end(&served.state, setup).await, SetupOutcome::Exited(0));
        assert_eq!(run_archive_script(&served.state, &archive).await.unwrap(), Some(0));
    }

    assert_eq!(
        std::fs::read_to_string(worktree.join("ran")).unwrap().lines().collect::<Vec<_>>(),
        ["setup-birch", "repo-archive", "repo-setup", "archive-birch"]
    );
}

#[tokio::test]
async fn setup_and_archive_append_both_streams_to_the_same_log() {
    let served = served().await;
    let setup = SetupWorkspace {
        source: served.source.clone(),
        path: served.own.clone(),
        env: vec![],
        script: Some("echo setup-out; echo setup-err >&2; exit 3".into()),
    };
    let archive = served.archiving(Some("echo archive-out; echo archive-err >&2"));

    let ended = SetupRuns::run_to_end(&served.state, setup).await;
    assert_eq!(run_archive_script(&served.state, &archive).await.unwrap(), Some(0));

    assert_eq!(ended, SetupOutcome::Exited(3));
    let log = log(&served.state);
    let lines: Vec<_> = log.lines().collect();
    assert!(
        lines.ends_with(&[
            "Running the setup script",
            "setup-out",
            "setup-err",
            "The setup script exited with 3",
            "Running the archive script",
            "archive-out",
            "archive-err",
        ]),
        "{lines:?}"
    );
}

#[tokio::test]
async fn a_repository_s_archive_script_runs_in_the_worktree_and_its_exit_code_is_returned() {
    for exits in [0, 1] {
        let served = served().await;
        let worktree = Path::new(&served.own);
        std::fs::create_dir_all(worktree.join(".conductor")).unwrap();
        let settings = format!("[scripts]\narchive = \"touch ran && exit {exits}\"\n");
        std::fs::write(worktree.join(".conductor/settings.toml"), settings).unwrap();

        let ended = run_archive_script(&served.state, &served.archiving(None)).await.unwrap();

        assert_eq!(ended, Some(exits));
        assert!(worktree.join("ran").exists(), "exiting {exits}: it didn't run in the worktree");
    }
}

#[tokio::test]
async fn a_workspace_made_from_a_clone_is_archived_and_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let source = remote(dir.path());
    let state = state(config(dir.path()));
    // As a hub asks for a workspace with its own machine.
    let folder = WorktreeFolder::Repository;

    let naming = NamesGitHas { repo_name: "repo".into(), source: source.clone(), folder };
    let named = names_git_has(&state, naming).await.unwrap();
    let made = prepare(&state, alder(&source, folder)).await.unwrap();
    let (path, worktree) = (made.path.clone(), Path::new(&made.path));
    run(worktree, &["commit", "-q", "--allow-empty", "-m", "work"]);
    let work = run(worktree, &["rev-parse", "HEAD"]);
    let setup = SetupWorkspace { script: None, source: source.clone(), path: path.clone(), env: vec![] };
    let set_up = SetupRuns::run_to_end(&state, setup).await;
    remove(&state, RemoveWorkspace { source: source.clone(), path: path.clone(), force: false, own: None })
        .await
        .unwrap();
    let archived = !worktree.exists();
    let restoring = RestoreWorkspace { source, path, branch: "alder/start".into(), archived: None };
    restore(&state, restoring, ready(Ok(None))).await.unwrap();

    assert_eq!(named.names, ["HEAD", "main", "origin"]);
    assert_eq!(worktree, dir.path().join("ws").join("repo"), "in its repository's folder, whatever it's named");
    assert_eq!(set_up, SetupOutcome::Exited(0), "with no script to run");
    assert!(archived, "its worktree was removed");
    assert_eq!(run(worktree, &["rev-parse", "HEAD"]), work, "back on its branch, with its work");
    let clones = std::fs::read_dir(dir.path().join("clones")).unwrap().map(|entry| entry.unwrap().path());
    let common = std::fs::canonicalize(run(worktree, &["rev-parse", "--path-format=absolute", "--git-common-dir"]));
    let clones: Vec<_> = clones.filter(|clone| !clone.ends_with(".making")).collect();
    assert_eq!(clones.len(), 1, "{clones:?}");
    assert_eq!(std::fs::canonicalize(&clones[0]).unwrap(), common.unwrap(), "made from the clone");
}

#[tokio::test]
async fn a_captured_archive_puts_a_workspace_back_once_its_clone_has_gone() {
    let dir = tempfile::tempdir().unwrap();
    let source = remote(dir.path());
    let state = state(config(dir.path()));
    let made = prepare(&state, alder(&source, WorktreeFolder::Workspace)).await.unwrap();
    let (path, worktree) = (made.path.clone(), Path::new(&made.path));
    run(worktree, &["commit", "-q", "--allow-empty", "-m", "ephemeral work"]);
    let work = run(worktree, &["rev-parse", "HEAD"]);

    let archived = capture_archive(&state, CaptureArchive { source: source.clone(), force: false }).await.unwrap();
    remove(&state, RemoveWorkspace { source: source.clone(), path: path.clone(), force: false, own: None })
        .await
        .unwrap();
    std::fs::remove_dir_all(dir.path().join("clones")).unwrap();
    let restoring = RestoreWorkspace { source, path, branch: "alder/start".into(), archived: None };
    restore(&state, restoring, ready(Ok(Some(archived)))).await.unwrap();

    assert_eq!(run(worktree, &["rev-parse", "HEAD"]), work);
}

#[tokio::test]
async fn a_base_image_script_runs_beside_both_worktrees_and_a_workspace_takes_over_just_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    // With no cache directory, Codex can't be installed.
    config.clis = agents_managed::AgentClis::new(None, Some("claude".into()), None, Some("agy".into()));
    let state = state(config);
    let source =
        |owner: &str| RepoSource::Clone { url: dir.path().join(owner).join("repo").to_string_lossy().into_owned() };
    let root = dir.path().join("ws");
    for owner in ["acme", "example"] {
        let origin = new_repo(&dir.path().join(owner));
        run(&origin, &["commit", "-qm", owner, "--allow-empty"]);
        let name = format!("{owner}-repo");
        let preparing = PrepareBaseImage { repo_name: name.clone(), source: source(owner) };

        let prepared = prepare_base_image(&state, preparing).await.unwrap();

        let failures = prepared.warnings.iter().filter(|warning| warning.contains("codex")).count();
        assert_eq!(failures, usize::from(owner == "acme"), "try each CLI once per image");
        assert_eq!(run(&origin, &["rev-parse", "HEAD"]), prepared.commit.as_str());
        assert_eq!(run(&root.join(name), &["rev-parse", "HEAD"]), prepared.commit.as_str());
    }

    let failed = run_image(&state, "echo 'missing tool' >&2; exit 17").await.unwrap();
    let log = log(&state);

    assert_eq!(failed.code, Some(17));
    assert_eq!(log.lines().last(), Some("missing tool"), "the hub adds the failure to the log");

    let script = "test -d acme-repo && test -d example-repo && echo built > example-repo/output";
    let built = run_image(&state, script).await.unwrap();
    let making = PrepareWorkspace {
        repo_name: "example-repo".into(),
        branch: "birch/start".into(),
        workspace_name: "birch".into(),
        ..alder(&source("example"), WorktreeFolder::Repository)
    };
    let made = prepare(&state, making).await.unwrap();

    assert_eq!(built.code, Some(0));
    assert_eq!(Path::new(&made.path), root.join("example-repo"), "the workspace has the worktree the script built in");
    assert_eq!(std::fs::read_to_string(root.join("example-repo/output")).unwrap(), "built\n");
    assert_eq!(run(&root.join("example-repo"), &["branch", "--show-current"]), "birch/start");
    assert_eq!(run(&root.join("acme-repo"), &["branch", "--show-current"]), "");
}

use std::path::Path;

use protocol::client::ErrorCode;
use protocol::model::{BranchName, Head};
use protocol::worker::{
    ArchiveScript, CaptureArchive, NamesGitHas, NamesGitHasReply, PrepareBaseImage, PrepareWorkspace, RemoveWorkspace,
    RepoSource, Request as _, RestoreWorkspace, SetupDone, SetupLog, SetupWorkspace, WorkerResponse, WorktreeFolder,
};

use super::super::add_child;
use super::support::{added, config, served};
use crate::git::tests::{new_repo, run};
use crate::serve::{Worker, handle};

#[tokio::test]
async fn ignored_files_are_copied_into_a_new_one_and_again_only_where_they_re_missing() {
    let served = served().await;
    let state = &served.worker.state;
    let env = Path::new(&served.child()).join(".env");

    let first = added(add_child(state, served.adding()).await);
    let copied_at_first = std::fs::read_to_string(&env).unwrap();
    std::fs::write(&env, "SECRET=2\n").unwrap();
    let kept = added(add_child(state, served.adding()).await);
    std::fs::remove_file(&env).unwrap();
    let again = added(add_child(state, served.adding()).await);

    assert_eq!((first.copied, copied_at_first.as_str()), (vec![".env".to_string()], "SECRET=1\n"));
    assert_eq!(first.branches.unwrap().head, Head::Branch { name: BranchName::from("alder/try") });
    assert!(kept.copied.is_empty(), "what was there was left: {:?}", kept.copied);
    assert_eq!(again.copied, [".env"], "copied again once it was missing");
}

#[tokio::test]
async fn project_scripts_override_the_repository_one_at_a_time_and_receive_the_workspace_environment() {
    let served = served().await;
    let worker = &served.worker;
    let ask = |request| handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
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
    for override_setup in [true, false] {
        let source = served.source.clone();
        let path = served.own.clone();
        let env = vec![("ROUNDHOUSE_PROJECT_NAME".to_owned(), "birch".to_owned())];
        let setup = SetupWorkspace {
            source: source.clone(),
            path: path.clone(),
            env: env.clone(),
            script: override_setup.then(|| "echo setup-$ROUNDHOUSE_PROJECT_NAME >> ran".into()),
        };
        let archive = ArchiveScript {
            source,
            path,
            env,
            script: (!override_setup).then(|| "echo archive-$ROUNDHOUSE_PROJECT_NAME >> ran".into()),
        };
        assert_eq!(ask(setup.into_request()).await.unwrap(), WorkerResponse::SetupDone(SetupDone { code: Some(0) }));
        ask(archive.into_request()).await.unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(worktree.join("ran")).unwrap().lines().collect::<Vec<_>>(),
        ["setup-birch", "repo-archive", "repo-setup", "archive-birch"]
    );
}

#[tokio::test]
async fn an_archive_script_that_fails_refuses_the_archive_and_one_that_passes_lets_it_go_on() {
    for (exits, refused) in [(0, None), (1, Some(ErrorCode::NeedsForce))] {
        let served = served().await;
        let worker = &served.worker;
        let worktree = Path::new(&served.own);
        std::fs::create_dir_all(worktree.join(".conductor")).unwrap();
        let settings = format!("[scripts]\narchive = \"touch ran && exit {exits}\"\n");
        std::fs::write(worktree.join(".conductor/settings.toml"), settings).unwrap();
        let script =
            ArchiveScript { script: None, source: served.source.clone(), path: served.own.clone(), env: vec![] };

        let answer =
            handle::<protocol::worker::WorkerResponse>(&worker.state, &worker.forwarders, Ok(script.into_request()))
                .await;

        assert_eq!(answer.as_ref().err().map(|e| e.code), refused, "exiting {exits}: {answer:?}");
        assert!(worktree.join("ran").exists(), "exiting {exits}: it didn't run in the worktree");
    }
}

#[tokio::test]
async fn a_workspace_made_from_a_clone_is_archived_and_put_back_through_the_worker_s_requests() {
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote.git");
    run(dir.path(), &["clone", "-q", "--bare", new_repo(dir.path()).to_str().unwrap(), remote.to_str().unwrap()]);
    let worker = Worker::new(config(dir.path()));
    let ask = |request| handle::<protocol::worker::WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
    let (source, branch) = (RepoSource::Clone { url: remote.to_string_lossy().into_owned() }, "alder/start");
    // As a hub asks for a workspace with its own machine.
    let folder = WorktreeFolder::Repository;
    let making = PrepareWorkspace {
        repo_name: "repo".into(),
        source: source.clone(),
        workspace_name: "alder".into(),
        branch: branch.into(),
        base_ref: None,
        folder,
    };

    let naming = NamesGitHas { repo_name: "repo".into(), source: source.clone(), folder };
    let named = ask(naming.into_request()).await;
    let Ok(WorkerResponse::WorkspaceReady(ready)) = ask(making.into_request()).await else { panic!("not made") };
    let (path, worktree) = (ready.path.clone(), Path::new(&ready.path));
    run(worktree, &["commit", "-q", "--allow-empty", "-m", "work"]);
    let work = run(worktree, &["rev-parse", "HEAD"]);
    let set_up =
        ask(SetupWorkspace { script: None, source: source.clone(), path: path.clone(), env: vec![] }.into_request())
            .await;
    ask(ArchiveScript { script: None, source: source.clone(), path: path.clone(), env: vec![] }.into_request())
        .await
        .unwrap();
    let removing = RemoveWorkspace { source: source.clone(), path: path.clone(), force: false, own: None };
    ask(removing.into_request()).await.unwrap();
    let archived = !worktree.exists();
    ask(RestoreWorkspace { source, path, branch: branch.into(), archived: None }.into_request()).await.unwrap();

    let git_has = ["HEAD", "main", "origin"].map(String::from).to_vec();
    assert_eq!(named.unwrap(), WorkerResponse::NamesGitHas(NamesGitHasReply { names: git_has }));
    assert_eq!(worktree, dir.path().join("ws").join("repo"), "in its repository's folder, whatever it's named");
    assert_eq!(set_up.unwrap(), WorkerResponse::SetupDone(SetupDone { code: Some(0) }));
    assert!(archived, "its worktree was removed");
    assert_eq!(run(worktree, &["rev-parse", "HEAD"]), work, "back on its branch, with its work");
    let clones = std::fs::read_dir(dir.path().join("clones")).unwrap().map(|entry| entry.unwrap().path());
    let common = std::fs::canonicalize(run(worktree, &["rev-parse", "--path-format=absolute", "--git-common-dir"]));
    let clones: Vec<_> = clones.filter(|clone| !clone.ends_with(".making")).collect();
    assert_eq!(clones.len(), 1, "{clones:?}");
    assert_eq!(std::fs::canonicalize(&clones[0]).unwrap(), common.unwrap(), "made from the clone");
}

#[tokio::test]
async fn capture_archive_and_restore_requests_wire_through_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote.git");
    run(dir.path(), &["clone", "-q", "--bare", new_repo(dir.path()).to_str().unwrap(), remote.to_str().unwrap()]);
    let worker = Worker::new(config(dir.path()));
    let ask = |request| handle::<protocol::worker::WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
    let (source, branch) = (RepoSource::Clone { url: remote.to_string_lossy().into_owned() }, "alder/start");
    let making = PrepareWorkspace {
        repo_name: "repo".into(),
        source: source.clone(),
        workspace_name: "alder".into(),
        branch: branch.into(),
        base_ref: None,
        folder: WorktreeFolder::Workspace,
    };
    let Ok(WorkerResponse::WorkspaceReady(ready)) = ask(making.into_request()).await else { panic!("not made") };
    let (path, worktree) = (ready.path.clone(), Path::new(&ready.path));
    run(worktree, &["commit", "-q", "--allow-empty", "-m", "ephemeral work"]);
    let work = run(worktree, &["rev-parse", "HEAD"]);
    let Ok(WorkerResponse::ArchivedGit(archived)) =
        ask(CaptureArchive { source: source.clone(), force: false }.into_request()).await
    else {
        panic!("expected ArchivedGit");
    };
    ask(RemoveWorkspace { source: source.clone(), path: path.clone(), force: false, own: None }.into_request())
        .await
        .unwrap();
    std::fs::remove_dir_all(dir.path().join("clones")).unwrap();
    ask(RestoreWorkspace { source, path, branch: branch.into(), archived: Some(archived) }.into_request())
        .await
        .unwrap();
    assert_eq!(run(worktree, &["rev-parse", "HEAD"]), work);
}

#[tokio::test]
async fn a_base_image_is_prepared_by_the_script_the_hub_sends_and_a_workspace_takes_its_worktree_over() {
    let dir = tempfile::tempdir().unwrap();
    let origin = new_repo(dir.path());
    let remote = dir.path().join("remote.git");
    run(dir.path(), &["clone", "-q", "--bare", origin.to_str().unwrap(), remote.to_str().unwrap()]);
    let worker = Worker::new(config(dir.path()));
    let ask = |request| handle::<protocol::worker::WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
    let source = RepoSource::Clone { url: remote.to_string_lossy().into_owned() };
    let preparing = PrepareBaseImage {
        repo_name: "repo".into(),
        source: source.clone(),
        script: Some("echo $WARM > built; exit 3".into()),
        env: vec![("WARM".into(), "yes".into())],
    };
    let making = PrepareWorkspace {
        repo_name: "repo".into(),
        source,
        workspace_name: "alder".into(),
        branch: "alder/start".into(),
        base_ref: None,
        folder: WorktreeFolder::Repository,
    };

    let prepared = ask(preparing.into_request()).await;
    let log = ask(SetupLog { path: String::new() }.into_request()).await;
    let ready = ask(making.into_request()).await;

    let worktree = dir.path().join("ws").join("repo");
    let Ok(WorkerResponse::BaseImagePrepared(prepared)) = prepared else { panic!("not prepared: {prepared:?}") };
    assert_eq!((prepared.code, prepared.base_ref.as_str()), (Some(3), "origin/main"), "what the script exited with");
    assert_eq!(prepared.commit.as_str(), run(&origin, &["rev-parse", "HEAD"]));
    assert_eq!(std::fs::read_to_string(worktree.join("built")).unwrap().trim(), "yes");
    let Ok(WorkerResponse::SetupLog(log)) = log else { panic!("no log: {log:?}") };
    assert!(log.text.contains("The image script exited with 3"), "{}", log.text);
    let Ok(WorkerResponse::WorkspaceReady(ready)) = ready else { panic!("not made: {ready:?}") };
    assert_eq!(Path::new(&ready.path), worktree, "the workspace has the worktree the script built in");
    assert_eq!(run(&worktree, &["branch", "--show-current"]), "alder/start");
    assert!(worktree.join("built").exists(), "with what the script built");
}

#[tokio::test]
async fn a_base_image_script_runs_beside_both_worktrees_and_a_workspace_takes_over_just_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    // With no cache directory, Codex can't be installed.
    config.clis = agents_managed::AgentClis::new(None, Some("claude".into()), None, Some("agy".into()));
    let worker = Worker::new(config);
    let ask = |request| handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
    let source =
        |owner: &str| RepoSource::Clone { url: dir.path().join(owner).join("repo").to_string_lossy().into_owned() };
    let root = dir.path().join("ws");
    for owner in ["acme", "example"] {
        let origin = new_repo(&dir.path().join(owner));
        run(&origin, &["commit", "-qm", owner, "--allow-empty"]);
        let name = format!("{owner}-repo");
        let preparing = PrepareBaseImage { repo_name: name.clone(), source: source(owner), script: None, env: vec![] };

        let prepared = ask(preparing.into_request()).await;

        let Ok(WorkerResponse::BaseImagePrepared(prepared)) = prepared else { panic!("not prepared: {prepared:?}") };
        assert_eq!(prepared.code, Some(0));
        let failures = prepared.warnings.iter().filter(|warning| warning.contains("codex")).count();
        assert_eq!(failures, usize::from(owner == "acme"), "try each CLI once per image");
        assert_eq!(run(&origin, &["rev-parse", "HEAD"]), prepared.commit.as_str());
        assert_eq!(run(&root.join(name), &["rev-parse", "HEAD"]), prepared.commit.as_str());
    }
    let failing = protocol::worker::RunImageScript { script: "echo 'missing tool' >&2; exit 17".into() };

    let failed = ask(failing.into_request()).await.unwrap();
    let log = ask(SetupLog { path: String::new() }.into_request()).await.unwrap();

    assert_eq!(failed, WorkerResponse::SetupDone(SetupDone { code: Some(17) }));
    let WorkerResponse::SetupLog(log) = log else { panic!("no log: {log:?}") };
    assert_eq!(log.text.lines().last(), Some("missing tool"), "the hub adds the failure to the log");

    let build = protocol::worker::RunImageScript {
        script: "test -d acme-repo && test -d example-repo && echo built > example-repo/output".into(),
    };
    let result = ask(build.into_request()).await.unwrap();
    assert_eq!(result, WorkerResponse::SetupDone(SetupDone { code: Some(0) }));
    assert_eq!(std::fs::read_to_string(root.join("example-repo/output")).unwrap(), "built\n");
    let making = PrepareWorkspace {
        repo_name: "example-repo".into(),
        source: source("example"),
        workspace_name: "birch".into(),
        branch: "birch/start".into(),
        base_ref: None,
        folder: WorktreeFolder::Repository,
    };

    ask(making.into_request()).await.unwrap();

    assert_eq!(run(&root.join("example-repo"), &["branch", "--show-current"]), "birch/start");
    assert_eq!(run(&root.join("acme-repo"), &["branch", "--show-current"]), "");
}

#[tokio::test]
async fn a_file_s_read_says_whether_git_ignores_it_and_still_reads_where_git_can_t_say() {
    use protocol::model::{FileContents, FileVersion, WorktreeFile};
    use protocol::worker::FileRead;

    let served = served().await;
    let own = Path::new(&served.own);
    std::fs::create_dir_all(own.join("ignored")).unwrap();
    std::fs::write(own.join("ignored/notes.md"), "one\n").unwrap();
    let plain = served.dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(plain.join("notes.md"), "one\n").unwrap();
    let read = async |folder: &Path, file: &str| {
        let request = FileRead { path: folder.to_str().unwrap().into(), file: file.into() };
        let answer =
            handle::<WorkerResponse>(&served.worker.state, &served.worker.forwarders, Ok(request.into_request()));
        let WorkerResponse::FileContents(read) = answer.await.unwrap() else { panic!("not a file's contents") };
        read
    };
    let one = FileContents::Text { text: "one\n".into(), version: Some(FileVersion::of(b"one\n")) };

    assert_eq!(read(own, "ignored/notes.md").await, WorktreeFile { contents: one.clone(), ignored: true });
    assert_eq!(read(own, "a.txt").await, one.clone().into());
    assert_eq!(read(&plain, "notes.md").await, one.into(), "not a repository, so git doesn't say");
}

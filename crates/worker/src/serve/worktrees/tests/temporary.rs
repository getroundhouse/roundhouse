use std::fs;
use std::path::{Path, PathBuf};

use protocol::worker::{ArchiveScript, Request as _, RestoreWorkspace, SetupDone, SetupWorkspace, WorkerResponse};

use super::super::{add_child, remove, restore};
use super::support::{Served, added, config, served};
use crate::serve::{Worker, handle};

async fn setup(served: &Served, worker: &Worker) -> PathBuf {
    let request = SetupWorkspace {
        source: served.source.clone(),
        path: served.own.clone(),
        script: Some(r#"printf %s "$TMPDIR" > .context/place"#.into()),
        env: vec![],
    };
    let answer = handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(request.into_request())).await;
    assert_eq!(answer.unwrap(), WorkerResponse::SetupDone(SetupDone { code: Some(0) }));
    fs::read_to_string(Path::new(&served.own).join(".context/place")).unwrap().into()
}

#[tokio::test]
async fn scripts_share_a_private_folder_across_a_restart_and_a_restored_workspace_gets_a_new_one() {
    let served = served().await;
    let worktree = Path::new(&served.own);
    let first = setup(&served, &served.worker).await;
    assert_eq!(first.parent().unwrap().canonicalize().unwrap(), served.dir.path().canonicalize().unwrap());
    assert!(first.is_dir());
    fs::write(first.join("kept"), "earlier").unwrap();

    let mut changed = config(served.dir.path());
    changed.scratch_dir = served.dir.path().join("different");
    fs::create_dir(&changed.scratch_dir).unwrap();
    let worker = Worker::new(changed);
    let script = ArchiveScript {
        source: served.source.clone(),
        path: served.own.clone(),
        script: Some(r#"test -f "$TMPDIR/kept""#.into()),
        env: vec![],
    };
    handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(script.into_request())).await.unwrap();
    remove(&worker.state, served.removing(&served.own, false)).await.unwrap();
    assert!(!first.exists());

    // A daemon left over from before the archive writes again.
    fs::create_dir_all(first.join("still running")).unwrap();
    assert!(!worktree.exists());
    let restoring = RestoreWorkspace {
        source: served.source.clone(),
        path: served.own.clone(),
        branch: "alder/start".into(),
        archived: None,
    };
    restore(&worker.state, restoring).await.unwrap();
    let second = setup(&served, &worker).await;

    assert_ne!(second, first);
    assert!(second.is_dir());
    assert!(!second.join("still running").exists());
}

#[tokio::test]
async fn removing_a_child_or_refusing_an_archive_keeps_the_folder() {
    let served = served().await;
    let state = &served.worker.state;
    let folder = setup(&served, &served.worker).await;
    added(add_child(state, served.adding()).await);
    remove(state, served.removing(&served.child(), false)).await.unwrap();
    assert!(folder.is_dir());

    fs::write(Path::new(&served.own).join("uncommitted"), "work").unwrap();
    remove(state, served.removing(&served.own, false)).await.unwrap_err();

    assert!(folder.is_dir());
    assert_eq!(setup(&served, &served.worker).await, folder);
}

#[tokio::test]
async fn a_name_taken_in_the_repository_or_shown_as_a_change_is_left_alone() {
    let served = served().await;
    let context = Path::new(&served.own).join(".context");
    let taken = context.join("tmp");
    fs::create_dir_all(&taken).unwrap();
    fs::write(taken.join("notes"), "keep").unwrap();

    let first = setup(&served, &served.worker).await;

    assert_eq!(fs::read_to_string(taken.join("notes")).unwrap(), "keep");
    assert!(!first.join("notes").exists());
    fs::remove_dir_all(&taken).unwrap();
    fs::write(context.join(".gitignore"), "place\n").unwrap();

    assert_eq!(setup(&served, &served.worker).await, first);
    assert!(!taken.exists());
}

#[tokio::test]
async fn concurrent_starts_share_the_folder_and_keep_the_machine_s_runtime_directory() {
    for runtime in [None, Some("given by the machine")] {
        let served = served().await;
        let mut config = config(served.dir.path());
        if let Some(runtime) = runtime {
            config.machine = config.machine.with("XDG_RUNTIME_DIR", runtime);
        }
        let worker = Worker::new(config);
        let given = worker.state.git_environment.current();
        let start = || worker.state.workspace_environment(Path::new(&served.own), &given);
        let (first, second) = tokio::join!(start(), start());
        let (first, second) = (first.unwrap(), second.unwrap());

        let directory = first.var("TMPDIR").unwrap();
        assert_eq!(second.var("TMPDIR").unwrap(), directory);
        assert_eq!(first.var("XDG_RUNTIME_DIR"), runtime.map(Into::into));
        let required = crate::serve::temporary::required_environment(&first);
        assert!(required.contains(&("TMPDIR".to_string(), directory.to_str().unwrap().into())));
        assert!(!required.iter().any(|(name, _)| name == "XDG_RUNTIME_DIR"));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn all_files_can_browse_read_and_edit_through_the_link() {
    use std::os::unix::fs::PermissionsExt as _;

    use protocol::model::{FileContents, TextHash, WorktreeFile};
    use protocol::worker::{FilePatch, FileRead, FileReadRange, FolderRead, ListFiles};

    let served = served().await;
    let directory = setup(&served, &served.worker).await;
    let path = &served.own;
    assert_eq!(directory.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::read_link(Path::new(path).join(".context/tmp")).unwrap(), directory);
    fs::create_dir(directory.join("logs")).unwrap();
    fs::write(directory.join("logs/run"), "hello\n").unwrap();

    let worker = Worker::new(config(served.dir.path()));
    let ask = |request| handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(request));
    let list = ListFiles { path: path.clone() };
    let WorkerResponse::Files(top) = ask(list.into_request()).await.unwrap() else { panic!() };
    assert!(top.folders.iter().any(|name| name == ".context" || name == ".context/tmp"), "{top:?}");
    let open = |folder: &str| ask(FolderRead { path: path.clone(), folder: folder.into() }.into_request());
    let WorkerResponse::Files(context) = open(".context").await.unwrap() else { panic!() };
    assert!(context.folders.contains(&".context/tmp".into()));
    let WorkerResponse::Files(tmp) = open(".context/tmp").await.unwrap() else { panic!() };
    assert_eq!(tmp.folders, [".context/tmp/logs"]);
    let WorkerResponse::Files(logs) = open(".context/tmp/logs").await.unwrap() else { panic!() };
    assert_eq!(logs.paths, [".context/tmp/logs/run"]);

    let file = logs.paths[0].clone();
    let read = FileRead { path: path.clone(), file: file.as_str().into() };
    let WorkerResponse::FileContents(read) = ask(read.into_request()).await.unwrap() else { panic!() };
    let WorktreeFile { contents: FileContents::Text { text, .. }, ignored } = read else { panic!() };
    assert_eq!(text, "hello\n");
    assert!(ignored, "as the link is, which git doesn't look past");
    let part = FileReadRange { path: path.clone(), file: file.clone(), start: 1, length: 3 };
    let WorkerResponse::FileRange(range) = ask(part.into_request()).await.unwrap() else { panic!() };
    assert_eq!(range.data.as_slice(), b"ell");

    let save = FilePatch {
        path: path.clone(),
        file: file.as_str().into(),
        patch: "@@ -1 +1 @@\n-hello\n+saved\n".into(),
        made_from: TextHash::of(&text),
    };
    ask(save.into_request()).await.unwrap();
    assert_eq!(fs::read_to_string(directory.join("logs/run")).unwrap(), "saved\n");
}

#[cfg(unix)]
#[tokio::test]
async fn neither_browsing_nor_archive_follows_a_substituted_link_or_one_inside_the_temporary_folder() {
    use std::os::unix::fs::symlink;

    use protocol::client::ErrorCode;
    use protocol::worker::FileRead;

    let served = served().await;
    let worker = &served.worker;
    let temporary = setup(&served, worker).await;
    let link = Path::new(&served.own).join(".context/tmp");
    let other = served.dir.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("keep"), "elsewhere").unwrap();
    symlink(&other, temporary.join("out")).unwrap();
    let read = |file: &str| {
        let request = FileRead { path: served.own.clone(), file: file.into() };
        handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(request.into_request()))
    };

    for file in [".context/tmp/out/keep", ".context/tmp/../other/keep", ".context/tmp//keep"] {
        assert_eq!(read(file).await.unwrap_err().code, ErrorCode::InvalidRequest);
    }
    fs::remove_file(&link).unwrap();
    symlink(&other, &link).unwrap();
    assert_eq!(setup(&served, worker).await, temporary);
    assert_eq!(fs::read_link(&link).unwrap(), other);
    assert_eq!(read(".context/tmp/keep").await.unwrap_err().code, ErrorCode::InvalidRequest);
    remove(&worker.state, served.removing(&served.own, false)).await.unwrap();

    assert!(!temporary.exists());
    assert_eq!(fs::read_to_string(other.join("keep")).unwrap(), "elsewhere");
}

#[cfg(unix)]
#[tokio::test]
async fn when_the_system_clears_the_folder_the_next_start_repairs_the_link() {
    let served = served().await;
    let temporary = setup(&served, &served.worker).await;
    fs::remove_dir_all(&temporary).unwrap();

    let again = setup(&served, &served.worker).await;

    assert_ne!(again, temporary);
    assert_eq!(fs::read_link(Path::new(&served.own).join(".context/tmp")).unwrap(), again);
    assert!(again.is_dir());
}

#[cfg(unix)]
#[tokio::test]
async fn a_stalled_git_ignore_check_doesnt_hold_up_a_start() {
    use std::time::Duration;
    let served = served().await;
    let git = served.dir.path().join("git");
    process::testing::write_program(&git, "#!/bin/sh\n: > asked; exec /bin/sleep 30\n").unwrap();
    let given = crate::testing::given().with("PATH", served.dir.path());
    let at = Path::new(&served.own);

    let start = served.worker.state.workspace_environment(at, &given);
    let environment = tokio::time::timeout(Duration::from_secs(5), start).await.expect("waited for git").unwrap();

    assert!(at.join("asked").is_file());
    assert!(Path::new(&environment.var("TMPDIR").unwrap()).is_dir());
    assert!(!at.join(".context/tmp").is_symlink());
}

#[tokio::test]
async fn the_workers_temporary_root_cannot_put_the_folder_back_inside_the_worktree() {
    let served = served().await;
    let at = Path::new(&served.own);
    let inside = at.join("inside");
    fs::create_dir(&inside).unwrap();
    let mut config = config(served.dir.path());
    config.scratch_dir = inside.clone();
    let worker = Worker::new(config);

    let result = worker.state.workspace_environment(at, &crate::testing::given()).await;

    assert!(result.is_err());
    assert_eq!(fs::read_dir(inside).unwrap().count(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn replacing_the_real_temporary_folder_cant_grant_access_or_give_away_the_replacement() {
    use protocol::worker::FileRead;

    let served = served().await;
    let worker = &served.worker;
    let first = setup(&served, worker).await;
    // Simulate file ID reuse by keeping the folder itself and clearing its contents.
    for entry in fs::read_dir(&first).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::write(first.join("keep"), "other").unwrap();
    let worker = Worker::new(config(served.dir.path()));
    let read = FileRead { path: served.own.clone(), file: ".context/tmp/keep".into() };

    let answer = handle::<WorkerResponse>(&worker.state, &worker.forwarders, Ok(read.into_request())).await;
    assert!(answer.is_err());
    let next = setup(&served, &worker).await;
    assert_ne!(first, next);
    fs::rename(&next, served.dir.path().join("moved")).unwrap();
    fs::create_dir(&next).unwrap();
    fs::write(next.join("keep"), "replacement").unwrap();
    remove(&worker.state, served.removing(&served.own, false)).await.unwrap();
    assert_eq!(fs::read_to_string(next.join("keep")).unwrap(), "replacement");
    assert_eq!(fs::read_to_string(first.join("keep")).unwrap(), "other");
}

#[tokio::test]
async fn temporary_files_wait_for_the_deleter_and_a_later_worker_retries_them() {
    use std::time::Duration;

    use process::Program;

    use crate::Deleter;

    let served = served().await;
    let first = setup(&served, &served.worker).await;
    fs::write(first.join("waiting"), "still here").unwrap();
    let mut failing = config(served.dir.path());
    // Hold both deletions until the archive has answered, then leave their files for a retry.
    let released = served.dir.path().join("released");
    let script = r#"while [ -d "$0" ] && [ ! -e "$0/released" ]; do sleep 0.01; done; exit 1"#;
    failing.deleter = Deleter(Program::new("/bin/sh", ["-c", script, served.dir.path().to_str().unwrap()]));
    let worker = Worker::new(failing);

    let archive = remove(&worker.state, served.removing(&served.own, false));
    let result = tokio::time::timeout(Duration::from_secs(10), archive).await;
    fs::write(released, "").unwrap();
    result.expect("the archive waited for deletion").unwrap();

    assert!(!first.exists());
    let waiting = fs::read_dir(served.dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.join("waiting").is_file())
        .expect("the worker deleted the files itself");
    let again = Worker::new(config(served.dir.path()));
    let restoring = RestoreWorkspace {
        source: served.source.clone(),
        path: served.own.clone(),
        branch: "alder/start".into(),
        archived: None,
    };
    restore(&again.state, restoring).await.unwrap();
    waiting::task::until(Duration::from_secs(10), "a later worker to delete the files", || !waiting.exists()).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_from_the_temporary_root_back_into_the_worktree_is_refused() {
    let served = served().await;
    let mut config = config(served.dir.path());
    config.scratch_dir = served.dir.path().join("link");
    std::os::unix::fs::symlink(&served.own, &config.scratch_dir).unwrap();
    let worker = Worker::new(config);

    let result = worker.state.workspace_environment(Path::new(&served.own), &crate::testing::given()).await;

    assert!(result.unwrap_err().message.contains("inside the worktree"));
}

#[tokio::test]
async fn settling_an_interrupted_archive_retires_the_old_folder_even_if_never_restored() {
    use protocol::worker::WorktreeThere;

    use super::super::there;

    let served = served().await;
    let first = setup(&served, &served.worker).await;
    // The old worker stopped between removing the worktree and retiring its temporary folder.
    fs::rename(&served.own, served.dir.path().join("aside")).unwrap();
    let worker = Worker::new(config(served.dir.path()));

    let present = there(&worker.state, WorktreeThere { path: served.own.clone() }).await.unwrap();

    assert!(!present.there);
    assert!(!first.exists());
}

#[tokio::test]
async fn restore_cannot_reuse_an_active_record_even_when_retirement_fails() {
    let served = served().await;
    let first = setup(&served, &served.worker).await;
    fs::rename(&served.own, served.dir.path().join("aside")).unwrap();
    let worker = Worker::new(config(served.dir.path()));
    let blocker = worker.state.config.state_dir.join("retired-temporary");
    fs::write(&blocker, "in the way").unwrap();
    let restoring = RestoreWorkspace {
        source: served.source.clone(),
        path: served.own.clone(),
        branch: "alder/start".into(),
        archived: None,
    };

    assert!(restore(&worker.state, restoring.clone()).await.is_err());
    assert!(!Path::new(&served.own).exists());
    fs::remove_file(&blocker).unwrap();
    restore(&worker.state, restoring).await.unwrap();

    assert!(!first.exists());
    assert_ne!(setup(&served, &worker).await, first);
}

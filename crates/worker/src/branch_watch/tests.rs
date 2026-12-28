use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::model::{BranchName, Branches, Head};
use tokio::task::JoinHandle;

use super::*;
use crate::git::tests::{new_repo, run};
use crate::latest::{Following, latest};
use crate::testing::given;

static MARKS: AtomicUsize = AtomicUsize::new(0);

struct Watching {
    worktree: PathBuf,
    following: Following<Option<Branches>>,
    task: JoinHandle<()>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Watching {
    fn start(worktree: &Path) -> Self {
        let (latest, following) = latest();
        let (_, given) = tokio::sync::watch::channel(Arc::new(given()));
        let task = tokio::spawn(watch(given, worktree.to_path_buf(), latest));
        Self { worktree: worktree.to_path_buf(), following, task }
    }

    async fn next(&mut self) -> Option<Branches> {
        waiting::task::for_signal("next branches", self.following.next()).await.unwrap().0
    }

    async fn branches(&mut self) -> Branches {
        self.next().await.expect("branches read")
    }

    fn git(&self, args: &[&str]) {
        run(&self.worktree, args);
    }
}

/// Writes sentinel files in the watched git directories and waits for the OS watcher to report them, so every earlier
/// filesystem event has been processed before returning what woke the watcher.
async fn flush(wakes: &Wakes) -> Vec<PathBuf> {
    let [git_dir, common_dir, _, _] = branches::watched(&wakes.places);
    let mark = format!("zz-mark-{}", MARKS.fetch_add(1, Ordering::Relaxed));
    let in_git = git_dir.directory.join(&mark);
    let in_common = common_dir.directory.join(&mark);
    std::fs::write(&in_git, "").unwrap();
    if in_common != in_git {
        std::fs::write(&in_common, "").unwrap();
    }
    let seen = |path: &Path| wakes.seen.lock().iter().any(|seen| seen == path);
    waiting::task::wait(format!("{mark} to be seen by branch watcher"), || seen(&in_git) && seen(&in_common)).await;
    let _ = std::fs::remove_file(&in_git);
    if in_common != in_git {
        let _ = std::fs::remove_file(&in_common);
    }
    wakes.seen.lock().clear();
    tokio::select! {
        biased;
        () = wakes.wake.notified() => {}
        () = std::future::ready(()) => {}
    }
    std::mem::take(&mut *wakes.woken.lock())
}

/// Starts watching `worktree`'s branches, and returns once anything heard before it was watching has come and gone.
async fn listening(worktree: &Path) -> (Arc<Wakes>, Option<Box<dyn Watcher + Send>>) {
    let places = branches::places(&given(), worktree).await.unwrap();
    let read = branches::read(&given(), worktree, &places).await.unwrap();
    let wakes = Arc::new(Wakes::new(places, Some(read)));
    let watcher = start(&wakes);
    let _ = flush(&wakes).await;
    (wakes, watcher)
}

fn heard(kind: EventKind, file: PathBuf) -> Event {
    Event::new(kind).add_path(file)
}

/// Every git command opens `HEAD` and the config, so a watcher woken by that would read again after each read it
/// made, for ever.
#[tokio::test]
async fn reading_the_branches_wakes_nothing_and_switching_does() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let worktree = dir.path().join("aspen");
    run(&repo, &["worktree", "add", "-q", "--no-track", "-b", "aspen", worktree.to_str().unwrap(), "main"]);
    let (wakes, _watcher) = listening(&worktree).await;

    branches::read(&given(), &worktree, &wakes.places).await.unwrap();
    let read = flush(&wakes).await;
    run(&worktree, &["switch", "-q", "-c", "header"]);
    waiting::task::for_signal("switch to wake branch watcher", wakes.wake.notified()).await;

    assert!(read.is_empty(), "woken by its own read: {read:?}");
}

#[tokio::test]
async fn another_worktrees_commit_wakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let (worktree, elm) = (dir.path().join("aspen"), dir.path().join("elm"));
    for (path, name) in [(&worktree, "aspen"), (&elm, "elm")] {
        run(&repo, &["worktree", "add", "-q", "--no-track", "-b", name, path.to_str().unwrap(), "main"]);
    }
    let (wakes, _watcher) = listening(&worktree).await;

    run(&elm, &["commit", "-q", "--allow-empty", "-m", "on elm"]);
    let [_, _, refs, _] = branches::watched(&wakes.places);
    let elm_ref = refs.directory.join("heads/elm");
    waiting::task::wait("branch watcher to see elm's commit", || {
        wakes.seen.lock().iter().any(|seen| seen == &elm_ref || seen.file_name() == Some(OsStr::new("elm")))
    })
    .await;
    let elsewhere = flush(&wakes).await;
    run(&worktree, &["commit", "-q", "--allow-empty", "-m", "on aspen"]);
    waiting::task::for_signal("own commit to wake branch watcher", wakes.wake.notified()).await;

    assert!(elsewhere.is_empty(), "woken by another worktree's commit: {elsewhere:?}");
}

/// The events are as inotify tells of them, whatever the OS the test runs on.
#[tokio::test]
async fn a_file_only_opened_or_read_doesnt_matter_and_one_written_does() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let places = branches::places(&given(), &repo).await.unwrap();
    let wakes = Wakes::new(places, None);
    let head = repo.canonicalize().unwrap().join(".git").join("HEAD");
    let access = |kind| heard(EventKind::Access(kind), head.clone());

    let opened = [AccessKind::Open(AccessMode::Any), AccessKind::Read, AccessKind::Close(AccessMode::Read)];
    let written = [
        heard(EventKind::Modify(notify::event::ModifyKind::Any), head.clone()),
        access(AccessKind::Close(AccessMode::Write)),
    ];

    assert!(!opened.into_iter().any(|kind| mattered(&wakes, &Ok(access(kind)))));
    assert!(written.into_iter().all(|event| mattered(&wakes, &Ok(event))));
}

#[tokio::test]
async fn it_sends_the_branches_at_once_and_again_when_they_change() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let worktree = dir.path().join("aspen");
    run(&repo, &["worktree", "add", "-q", "--no-track", "-b", "aspen", worktree.to_str().unwrap(), "main"]);
    let mut watching = Watching::start(&worktree);

    let at_once = watching.branches().await;
    watching.git(&["switch", "-q", "-c", "header"]);
    let switched = watching.branches().await;

    assert_eq!(at_once.head, Head::Branch { name: BranchName::from("aspen") });
    assert_eq!(switched.head, Head::Branch { name: BranchName::from("header") });
}

/// A push rewrites only the ref for the branch upstream, which it then has to be watching.
#[tokio::test]
async fn it_sends_a_push_of_a_branch_already_pushed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let origin = dir.path().join("origin.git");
    run(dir.path(), &["init", "-q", "--bare", origin.to_str().unwrap()]);
    run(&repo, &["remote", "add", "origin", origin.to_str().unwrap()]);
    let worktree = dir.path().join("aspen");
    run(&repo, &["worktree", "add", "-q", "--no-track", "-b", "aspen", worktree.to_str().unwrap(), "main"]);
    run(&worktree, &["push", "-q", "-u", "origin", "aspen"]);
    let mut watching = Watching::start(&worktree);
    watching.branches().await;
    watching.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
    let committed = watching.branches().await;

    watching.git(&["push", "-q"]);
    let pushed = watching.branches().await;

    let upstream_tip = |branches: &Branches| branches.checked_out()?.upstream.as_ref()?.tip.clone();
    let tip = committed.checked_out().map(|branch| branch.tip.clone());
    assert_ne!(upstream_tip(&committed), tip);
    assert_eq!(upstream_tip(&pushed), tip);
}

/// Where the worktree keeps its HEAD and reflog in its own reftable, which a switch rewrites.
#[tokio::test]
async fn it_sends_a_switch_in_a_reftable_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    if !crate::git::branches::tests::reftable(&repo) {
        eprintln!("skipped: this git can't make a reftable");
        return;
    }
    let worktree = dir.path().join("aspen");
    run(&repo, &["worktree", "add", "-q", "--no-track", "-b", "aspen", worktree.to_str().unwrap(), "main"]);
    run(&repo, &["branch", "header"]);
    let mut watching = Watching::start(&worktree);
    watching.branches().await;

    watching.git(&["switch", "-q", "header"]);

    assert_eq!(watching.branches().await.head, Head::Branch { name: BranchName::from("header") });
}

#[tokio::test]
async fn a_folder_in_no_repository_is_told_as_none_at_once() {
    let dir = tempfile::tempdir().unwrap();

    assert_eq!(Watching::start(dir.path()).next().await, None);
}

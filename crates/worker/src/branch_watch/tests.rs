use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::model::{BranchName, Branches, Head};
use tokio::sync::mpsc;

use super::*;
use crate::git::tests::{new_repo, run};
use crate::serve::Outgoing;
use crate::testing::given;

static MARKS: AtomicUsize = AtomicUsize::new(0);

struct Watching {
    worktree: PathBuf,
    frames: mpsc::Receiver<Outgoing>,
    _stopping: watch::Sender<bool>,
}

impl Watching {
    /// Returns once the first frame is sent.
    async fn start(worktree: &Path) -> Self {
        Self::start_as(worktree, Whose::Own).await
    }

    async fn start_as(worktree: &Path, whose: Whose) -> Self {
        let (frames, received) = mpsc::channel(16);
        let outbox = Arc::new(Outbox::default());
        outbox.attach(frames, false).await;
        let stopping = watch::Sender::new(false);
        let (first, sent) = oneshot::channel();
        let (_, given) = tokio::sync::watch::channel(Arc::new(given()));
        tokio::spawn(watch(given, worktree.to_path_buf(), whose, outbox, stopping.subscribe(), first));
        waiting::task::for_signal("first branches frame", sent).await.unwrap();
        Self { worktree: worktree.to_path_buf(), frames: received, _stopping: stopping }
    }

    async fn next(&mut self) -> Branches {
        let frame = waiting::task::for_signal("next branches frame", self.frames.recv()).await.unwrap().frame;
        let WorkerFrame::Branches { branches } = &*frame else { panic!("not the branches: {frame:?}") };
        branches.clone()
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
    let mut watching = Watching::start(&worktree).await;

    let at_once = watching.frames.try_recv().expect("sent before it said it was watching").frame;
    let WorkerFrame::Branches { branches: at_once } = &*at_once else { panic!() };
    watching.git(&["switch", "-q", "-c", "header"]);
    let switched = watching.next().await;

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
    let mut watching = Watching::start(&worktree).await;
    watching.next().await;
    watching.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
    let committed = watching.next().await;

    watching.git(&["push", "-q"]);
    let pushed = watching.next().await;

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
    let mut watching = Watching::start(&worktree).await;
    watching.next().await;

    watching.git(&["switch", "-q", "header"]);

    assert_eq!(watching.next().await.head, Head::Branch { name: BranchName::from("header") });
}

#[tokio::test]
async fn another_worktree_s_branches_are_sent_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let mut watching = Watching::start_as(&repo, Whose::Child).await;

    let frame = waiting::task::for_signal("child branches frame", watching.frames.recv()).await.unwrap().frame;

    let WorkerFrame::ChildBranches { path, branches } = &*frame else { panic!("not another's: {frame:?}") };
    assert_eq!(Path::new(path), repo);
    assert_eq!(branches.head, Head::Branch { name: BranchName::from("main") });
}

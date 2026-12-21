use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use protocol::model::{ChangeStatus, ChangeSummary};
use protocol::worker::WorkerFrame;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::each_folder::EachFolder;
use super::from_the_top::FromTheTop;
use super::heard::{Heard, News};
use super::system;
use super::system::Watching;
use super::watching::*;
use crate::git::ChangeSummaries;
use crate::git::tests::{new_repo, prepare, run};
use crate::serve::{Outbox, Outgoing};
use crate::testing::given;

/// Each way a platform watches, tested whichever platform runs the tests.
const WAYS: [&str; 3] = ["each folder", "from the top", "each folder at the top"];

fn watching(heard: &Arc<Heard>, way: &str) -> Box<dyn Watching> {
    match way {
        "each folder" => Box::new(EachFolder::start(heard, usize::MAX).unwrap()),
        "from the top" => Box::new(FromTheTop::start(heard, false).unwrap()),
        _ => Box::new(FromTheTop::start(heard, true).unwrap()),
    }
}

/// A worktree of a repository that ignores `ignored/` and `build/` wherever they are, with `src/` tracked.
async fn worktree(dir: &Path) -> PathBuf {
    let repo = new_repo(dir);
    std::fs::write(repo.join(".gitignore"), "ignored/\nbuild/\n").unwrap();
    std::fs::create_dir_all(repo.join("src/deep")).unwrap();
    std::fs::write(repo.join("src/deep/b.rs"), "fn b() {}\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "src"]);
    let prepared = prepare(&dir.join("ws"), &repo, "alder", None).await.unwrap();
    std::fs::create_dir_all(Path::new(&prepared.path).join("ignored/deep")).unwrap();
    PathBuf::from(prepared.path)
}

async fn heard(worktree: &Path) -> Arc<Heard> {
    heard_of(&given(), worktree).await
}

static MARKS: AtomicUsize = AtomicUsize::new(0);

struct UpToMark {
    /// The marks' own left out.
    paths: Vec<PathBuf>,
    news: News,
}

/// Makes a folder at the top and waits until it's heard, so everything before it has been too, and takes what was.
/// A file written before a mark can still be told of after it, since its close comes once every process holding it has
/// closed it, as a git forked by a test beside this one does only on starting, so a test looks for what it wrote rather
/// than for nothing at all.
async fn marked(heard: &Heard) -> UpToMark {
    let mark = format!("{MARK}{}", MARKS.fetch_add(1, Ordering::Relaxed));
    std::fs::create_dir(heard.root.join(&mark)).unwrap();
    waiting::task::wait(format!("{mark} to be heard"), || {
        heard.paths.lock().iter().any(|path| path.file_name() == Some(OsStr::new(&mark)))
    })
    .await;
    let paths = std::mem::take(&mut *heard.paths.lock());
    let marks = |path: &PathBuf| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(MARK));
    let paths = paths.into_iter().filter(|path| !marks(path)).collect();
    // What the mark woke, which nothing waits for.
    tokio::select! {
        biased;
        () = heard.wake.notified() => {}
        () = std::future::ready(()) => {}
    }
    UpToMark { paths, news: heard.take() }
}

const MARK: &str = "zz-mark-";

fn named(paths: &[PathBuf], wanted: &str) -> bool {
    paths.iter().any(|path| path.ends_with(wanted))
}

fn in_folder<'a>(heard: &Heard, paths: &'a [PathBuf], folder: &str) -> Vec<&'a PathBuf> {
    paths.iter().filter(|path| path.starts_with(heard.root.join(folder))).collect()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn an_ignored_folder_wakes_no_summary() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    let heard = heard(&worktree).await;

    for way in WAYS {
        let _watching = watching(&heard, way);
        marked(&heard).await;
        for n in 0..200 {
            write(&worktree.join(format!("ignored/deep/{n}.o")), "built");
        }
        let built = marked(&heard).await;
        write(&worktree.join("src/deep/b.rs"), &format!("fn b() {{ /* {way} */ }}\n"));
        let edited = marked(&heard).await;

        assert_eq!(
            in_folder(&heard, &built.paths, "ignored"),
            [] as [&PathBuf; 0],
            "{way}: a build into ignored/ woke it"
        );
        assert!(named(&edited.paths, "src/deep/b.rs"), "{way}: an edit to src/deep/b.rs didn't");
    }
}

/// The index is in the worktree's git directory, outside the worktree.
#[tokio::test]
async fn staging_a_file_wakes_a_summary() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    write(&worktree.join("new.rs"), "fn new() {}\n");
    let heard = heard(&worktree).await;
    let git_dir = heard.git_dir.clone().expect("git said where its directory is");

    for way in WAYS {
        let _watching = watching(&heard, way);
        marked(&heard).await;
        run(&worktree, &["add", "new.rs"]);
        let staged = marked(&heard).await;
        run(&worktree, &["reset", "-q", "new.rs"]);
        marked(&heard).await;

        assert!(staged.paths.contains(&git_dir.join("index")), "{way}: staging didn't wake it: {:?}", staged.paths);
    }
}

/// `build/` is ignored wherever it is, so one in a new folder isn't watched, while the new folder's other folders are.
#[tokio::test]
async fn a_new_folder_is_watched_unless_git_ignores_it() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    let heard = heard(&worktree).await;

    for way in WAYS {
        let mut os = Some(watching(&heard, way));
        marked(&heard).await;
        let top = format!("pkg-{}", way.replace(' ', "-"));
        let made = worktree.join(&top);
        std::fs::create_dir_all(made.join("inner")).unwrap();
        std::fs::create_dir_all(made.join("build/out")).unwrap();
        let news = marked(&heard).await.news;
        take_in(&given(), &worktree, &heard, &mut os, news).await;

        write(&made.join("build/out/x.o"), "built");
        let built = marked(&heard).await;
        write(&made.join("inner/c.rs"), "fn c() {}\n");
        let edited = marked(&heard).await;

        assert!(os.is_some(), "{way}: it gave up its watch");
        let into_build = in_folder(&heard, &built.paths, &format!("{top}/build"));
        assert_eq!(into_build, [] as [&PathBuf; 0], "{way}: a build into a new build/ woke it");
        assert!(named(&edited.paths, "inner/c.rs"), "{way}: an edit in a new folder's folder didn't");
    }
}

#[tokio::test]
async fn a_gitignore_changed_changes_what_wakes_a_summary() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    std::fs::create_dir_all(worktree.join("logs")).unwrap();
    let heard = heard(&worktree).await;
    let mut os = system::start(&heard).await;
    marked(&heard).await;

    write(&worktree.join(".gitignore"), "ignored/\nbuild/\nlogs/\n");
    let changed = marked(&heard).await.news;
    let ignores_changed = changed.ignores_changed;
    take_in(&given(), &worktree, &heard, &mut os, changed).await;
    marked(&heard).await;
    write(&worktree.join("logs/today.log"), "a line\n");
    let logged = marked(&heard).await;

    assert!(ignores_changed, "the .gitignore wasn't heard to change");
    assert_eq!(
        in_folder(&heard, &logged.paths, "logs"),
        [] as [&PathBuf; 0],
        "writing into logs/, ignored since, woke it"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_reached_through_a_link_is_heard_by_its_own_path() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    std::os::unix::fs::symlink("src/deep", worktree.join("zz-link")).unwrap();
    let heard = heard(&worktree).await;

    for way in WAYS {
        let _watching = watching(&heard, way);
        marked(&heard).await;
        write(&worktree.join("src/deep/b.rs"), &format!("fn b() {{ /* {way} */ }}\n"));
        let named = marked(&heard).await.paths;

        assert!(!named.is_empty(), "{way}: the edit wasn't heard");
        assert!(named.iter().all(|path| path.ends_with("src/deep/b.rs")), "{way}: named {named:?}");
    }
}

#[tokio::test]
async fn a_watch_of_more_folders_than_it_may_hold_holds_none_and_reads_on_a_timer() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    let heard = heard(&worktree).await;
    // The top, src/, src/deep/ and the worktree's git directory, but not ignored/ or what's in it.
    let needs = 4;

    let too_few = EachFolder::start(&heard, needs - 1);
    let just_enough = EachFolder::start(&heard, needs).expect("watching as many as it may");
    let mut os = Some(Box::new(just_enough) as Box<dyn Watching>);
    let while_watched = settling(os.as_deref());
    std::fs::create_dir_all(worktree.join("more")).unwrap();
    let news = News { folders_made: vec![heard.root.join("more")], ..News::default() };
    take_in(&given(), &worktree, &heard, &mut os, news).await;

    assert!(too_few.is_none());
    assert!(os.is_none(), "it kept a watch that can't hold every folder");
    // The OS's watcher holds what it tells until it has let go.
    waiting::task::wait("the OS's watcher to let go", || Arc::strong_count(&heard) == 1).await;
    assert_eq!(while_watched.at_least_every, Duration::from_mins(5));
    assert_eq!(settling(os.as_deref()).at_least_every, Duration::from_secs(10));
}

struct Watched {
    frames: mpsc::Receiver<Outgoing>,
    passes: Arc<AtomicUsize>,
    _stopping: watch::Sender<bool>,
}

impl Watched {
    async fn start(worktree: &Path) -> Self {
        let (frames, received) = mpsc::channel(16);
        let outbox = Arc::new(Outbox::default());
        outbox.attach(frames, false).await;
        let hub = outbox.connection().await.unwrap();
        let stopping = watch::Sender::new(false);
        let (_, given) = watch::channel(Arc::new(given()));
        let watched = super::Watched { worktree: worktree.to_path_buf(), base_ref: None, report_failures: true };
        let passes = Arc::new(AtomicUsize::new(0));
        let count = passes.clone();
        let watching = watch_with(
            given,
            ChangeSummaries::default(),
            watched,
            outbox.clone(),
            hub,
            stopping.subscribe(),
            move || {
                count.fetch_add(1, Ordering::SeqCst);
            },
        );
        tokio::spawn(watching);
        Self { frames: received, passes, _stopping: stopping }
    }

    fn passes(&self) -> usize {
        self.passes.load(Ordering::SeqCst)
    }

    /// Drops the frame, so the watch can send the next.
    async fn next(&mut self) -> ChangeSummary {
        let outgoing = waiting::task::for_signal("changes summary frame", self.frames.recv()).await.unwrap();
        let WorkerFrame::Changes { summary, .. } = &*outgoing.frame else {
            panic!("not a summary: {:?}", outgoing.frame)
        };
        summary.clone().expect("a successful read")
    }
}

fn status_of(summary: &ChangeSummary, path: &str) -> Option<ChangeStatus> {
    summary.files.iter().find(|file| file.path == path).map(|file| file.status)
}

/// Writing a file's own content back leaves the summary as it was.
#[tokio::test]
async fn the_watch_sends_a_summary_at_once_and_again_only_when_it_differs() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    let mut watched = Watched::start(&worktree).await;

    let first = watched.next().await;
    write(&worktree.join("a.txt"), "one\nand two\n");
    let edited = watched.next().await;
    let after_edit = watched.passes();
    write(&worktree.join("a.txt"), "one\nand two\n");
    waiting::task::wait("watch to re-read unchanged a.txt", || watched.passes() > after_edit).await;
    write(&worktree.join("b.txt"), "new\n");
    let after_unchanged = watched.next().await;

    assert_eq!(first.files, []);
    assert_eq!(status_of(&edited, "a.txt"), Some(ChangeStatus::Modified));
    assert_eq!(
        status_of(&after_unchanged, "b.txt"),
        Some(ChangeStatus::Untracked),
        "a duplicate a.txt summary was sent ahead of b.txt: {after_unchanged:?}"
    );
}

/// The OS tells only of the folder, not of the files already in it, as in one moved into the worktree.
#[tokio::test]
async fn a_file_in_a_new_folder_is_in_the_next_summary() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = worktree(dir.path()).await;
    let mut watched = Watched::start(&worktree).await;
    watched.next().await;
    let made_elsewhere = dir.path().join("made-elsewhere");
    for n in 0..5 {
        write(&made_elsewhere.join(format!("deeper/{n}.rs")), "fn f() {}\n");
    }

    std::fs::rename(&made_elsewhere, worktree.join("fresh")).unwrap();
    let summary = watched.next().await;
    write(&worktree.join("fresh/deeper/late.rs"), "fn late() {}\n");
    let late = watched.next().await;

    let listed: Vec<&str> = summary.files.iter().map(|file| file.path.as_str()).collect();
    let moved_in =
        ["fresh/deeper/0.rs", "fresh/deeper/1.rs", "fresh/deeper/2.rs", "fresh/deeper/3.rs", "fresh/deeper/4.rs"];
    assert_eq!(listed, moved_in);
    assert!(summary.files.iter().all(|file| file.status == ChangeStatus::Untracked), "{:?}", summary.files);
    assert_eq!(status_of(&late, "fresh/deeper/late.rs"), Some(ChangeStatus::Untracked));
}

#[test]
fn the_os_s_watch_is_due_again_by_the_time_since_it_last_started() {
    let (started, every) = (Instant::now(), Duration::from_mins(5));

    let cases = [
        (Some(every), Duration::from_secs(299), false),
        (Some(every), Duration::from_secs(300), true),
        (None, Duration::from_hours(9), false),
    ];

    for (every, after, due) in cases {
        assert_eq!(due_again(every, started, started + after), due, "every {every:?}, after {after:?}");
    }
}

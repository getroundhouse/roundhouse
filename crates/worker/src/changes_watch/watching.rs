use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use process::Environment;
use protocol::model::ChangeSummary;
use protocol::worker::SummarizeChanges;
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::{debug, info};

use super::heard::{Heard, News};
use super::ignored::Ignored;
use super::system::{self, Watching};
use crate::git::{self, ChangeSummaries, path_for_git, path_from_git};
use crate::latest::Latest;
use crate::settling::Settling;

/// Quiet for 100 ms, as a save or a checkout writes several files in a row, and at most a second, as a long run of
/// edits doesn't stop.
const SETTLING: Settling = Settling {
    quiet: crate::settling::QUIET,
    at_most: Some(Duration::from_secs(1)),
    at_least_every: Duration::from_mins(5),
};

/// Every ten seconds, which the hub still counts as keeping the summary current.
const WHERE_THE_OS_WONT_WATCH: Settling = Settling { at_least_every: Duration::from_secs(10), ..SETTLING };

/// Tells `latest` of each summary that differs from the last, and of `None` while the changes can't be read. Runs until
/// it's dropped.
pub(crate) async fn watch(
    gives: impl Fn() -> Arc<Environment>,
    changes: ChangeSummaries,
    asked: SummarizeChanges,
    latest: Latest<Option<ChangeSummary>>,
    base_changed: watch::Receiver<()>,
) {
    watch_with(gives, changes, asked, latest, base_changed, || {}).await;
}

pub(super) async fn watch_with(
    gives: impl Fn() -> Arc<Environment>,
    changes: ChangeSummaries,
    asked: SummarizeChanges,
    mut latest: Latest<Option<ChangeSummary>>,
    mut base_changed: watch::Receiver<()>,
    mut on_pass: impl FnMut(),
) {
    let worktree = PathBuf::from(asked.path);
    let heard = heard_of(&gives(), &worktree).await;
    // Watching before the first read, so a change made while it reads is heard.
    let mut os = system::start(&heard).await;
    loop {
        let now = gives();
        take_in(&now, &worktree, &heard, &mut os, heard.take()).await;
        let began = Instant::now();
        let read = changes.summarize(&now, &worktree, asked.base_ref.as_deref(), asked.review.as_ref()).await;
        if let Err(e) = &read {
            debug!(
                name: "changes.unread",
                worktree = %worktree.display(),
                error = e.message,
                "Couldn't sum up a worktree's changes"
            );
        }
        on_pass();
        latest.tell(read.ok());
        let took = began.elapsed();
        let settling = settling(os.as_deref());
        tokio::select! {
            () = settling.wait(&heard.wake) => {}
            Ok(()) = base_changed.changed() => {}
        }
        paced(began + took * 2).await;
    }
}

pub(super) fn settling(os: Option<&dyn Watching>) -> Settling {
    if os.is_some() { SETTLING } else { WHERE_THE_OS_WONT_WATCH }
}

/// What git can't say leaves the watch hearing more, which costs only summaries that find nothing new.
pub(super) async fn heard_of(given: &Environment, worktree: &Path) -> Arc<Heard> {
    // As the OS names what it tells of, which macOS does with every link followed.
    let named = |path: PathBuf| std::fs::canonicalize(&path).unwrap_or(path);
    let git_dir = match git::ignored::git_dir(given, worktree).await {
        Ok(git_dir) => Some(named(git_dir)),
        Err(e) => {
            debug!(
                name: "changes.git_directory_unfound",
                worktree = %worktree.display(),
                error = e.message,
                "Couldn't find a worktree's git directory"
            );
            None
        }
    };
    Arc::new(Heard::new(named(worktree.to_path_buf()), git_dir, ignored(given, worktree).await))
}

async fn ignored(given: &Environment, worktree: &Path) -> Ignored {
    match git::ignored::ignored(given, worktree).await {
        Ok(listed) => Ignored::listed(&listed),
        Err(e) => {
            debug!(
                name: "changes.ignored_unlisted",
                worktree = %worktree.display(),
                error = e.message,
                "Couldn't list what git ignores"
            );
            Ignored::default()
        }
    }
}

/// A new folder's folders are read a level at a time, even where the worktree is watched from the top, since they can
/// be made before the OS tells of them, and what git ignores among them has to be known to drop what's heard of them.
pub(super) async fn take_in(
    given: &Environment,
    worktree: &Path,
    heard: &Arc<Heard>,
    os: &mut Option<Box<dyn Watching>>,
    news: News,
) {
    let News { folders_made, folders_gone, ignores_changed, lost_track } = news;
    if lost_track || ignores_changed {
        *heard.ignored.write() = ignored(given, worktree).await;
        drop(os.take());
        *os = system::start(heard).await;
        return;
    }
    let Some(watching) = os else { return };
    watching.forget(&folders_gone);
    let mut level: Vec<PathBuf> = folders_made;
    level.sort();
    level.dedup();
    while !level.is_empty() {
        let kept = not_ignored(given, worktree, heard, level).await;
        if watching.add(&kept).is_err() {
            info!(
                name: "changes.watch_too_big",
                worktree = %worktree.display(),
                "A worktree has more folders than its watch may hold, so it's read on a timer"
            );
            *os = None;
            return;
        }
        level = system::folders_in_each(kept).await;
    }
}

/// Which of `folders` git doesn't ignore, adding those it does to `heard`'s.
async fn not_ignored(given: &Environment, worktree: &Path, heard: &Heard, folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let from_top: Vec<(PathBuf, PathBuf)> = folders
        .into_iter()
        .filter_map(|folder| Some((folder.strip_prefix(&heard.root).ok()?.to_path_buf(), folder)))
        .filter(|(from_top, _)| !heard.ignored.read().covers(from_top))
        .collect();
    let asked: Vec<Vec<u8>> = from_top.iter().map(|(from_top, _)| path_for_git(from_top)).collect();
    let ignored: Vec<PathBuf> = match git::ignored::which_ignored(given, worktree, &asked).await {
        Ok(ignored) => ignored.iter().map(|path| path_from_git(path)).collect(),
        // Watched, then, which costs only what it hears.
        Err(e) => {
            debug!(
                name: "changes.ignored_folders_unread",
                worktree = %worktree.display(),
                error = e.message,
                "Couldn't ask git which new folders it ignores"
            );
            Vec::new()
        }
    };
    let mut kept = Vec::new();
    let mut taken = heard.ignored.write();
    for (from_top, folder) in from_top {
        if ignored.contains(&from_top) {
            taken.add_folder(from_top);
        } else {
            kept.push(folder);
        }
    }
    kept
}

/// Waits until `until`, so the next summary begins no sooner after the last ended than the last took, which holds a
/// slow one to half a core while files go on changing.
#[expect(clippy::disallowed_methods, reason = "pacing summaries by how long the last one took")]
async fn paced(until: Instant) {
    tokio::time::sleep_until(until).await;
}

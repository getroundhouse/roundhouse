use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use notify::{Event, PollWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use process::Environment;
use protocol::model::Branches;
use tokio::sync::{Notify, watch};
use tracing::{debug, warn};

use crate::git::branches;
use crate::git::branches::{Places, Read};
use crate::latest::Latest;
use crate::settling::{Settling, Told};

/// Quiet short enough that the hub hears of a push at once, with no `at_most`, since git writes a ref in a moment.
const SETTLING: Settling =
    Settling { quiet: Duration::from_millis(100), at_most: None, at_least_every: Duration::from_mins(5) };

const LOOK_FOR_THE_REPOSITORY_EVERY: Duration = Duration::from_mins(1);

const POLL_EVERY: Duration = Duration::from_secs(1);

pub(super) struct Wakes {
    pub(super) places: Places,
    /// The last read, which says which refs' files matter.
    pub(super) last: Mutex<Option<Read>>,
    pub(super) wake: Notify,
    #[cfg(test)]
    pub(super) seen: Mutex<Vec<PathBuf>>,
    #[cfg(test)]
    pub(super) woken: Mutex<Vec<PathBuf>>,
}

impl Wakes {
    pub(super) fn new(places: Places, last: Option<Read>) -> Self {
        Self {
            places,
            last: Mutex::new(last),
            wake: Notify::new(),
            #[cfg(test)]
            seen: Mutex::new(Vec::new()),
            #[cfg(test)]
            woken: Mutex::new(Vec::new()),
        }
    }

    #[cfg(test)]
    fn note_for_test(&self, event: &notify::Result<Event>, woke: bool) {
        if let Ok(event) = event {
            self.seen.lock().extend(event.paths.iter().cloned());
            if woke {
                self.woken.lock().extend(event.paths.iter().cloned());
            }
        }
    }

    #[cfg(not(test))]
    #[expect(clippy::unused_self, reason = "a test's version keeps it on `self`")]
    fn note_for_test(&self, _event: &notify::Result<Event>, _woke: bool) {}
}

/// Tells `latest` of the branches each time they change. If they can't be read at first it says so with `None`, and a
/// later read that fails leaves them as they were. Runs until it's dropped.
pub(crate) async fn watch(
    given: watch::Receiver<Arc<Environment>>,
    worktree: PathBuf,
    mut latest: Latest<Option<Branches>>,
) {
    let wakes = Arc::new(Wakes::new(repository(&given, &worktree, &mut latest).await, None));
    // Watching before the first read, so a change made while it reads is heard.
    let _watching = start(&wakes);
    loop {
        // Each read with what's given then, so a credential set since reaches it.
        let now = given.borrow().clone();
        read(&now, &worktree, &wakes, &mut latest).await;
        SETTLING.wait(&wakes.wake).await;
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "how often a worktree whose repository can't be found yet is looked at again"
)]
async fn repository(
    given: &watch::Receiver<Arc<Environment>>,
    worktree: &Path,
    latest: &mut Latest<Option<Branches>>,
) -> Places {
    loop {
        let given = given.borrow().clone();
        match branches::places(&given, worktree).await {
            Ok(places) => return places,
            Err(e) => {
                debug!(
                    name: "branches.repository_unfound",
                    worktree = %worktree.display(),
                    error = e.message,
                    "Couldn't find a worktree's repository"
                );
            }
        }
        latest.tell(None);
        tokio::time::sleep(LOOK_FOR_THE_REPOSITORY_EVERY).await;
    }
}

/// The OS's own watcher, or one that polls where that can't be had. `None` when neither can, which leaves only the
/// reads every few minutes.
pub(super) fn start(wakes: &Arc<Wakes>) -> Option<Box<dyn Watcher + Send>> {
    let heard = {
        let wakes = wakes.clone();
        move |event: notify::Result<Event>| {
            let woke = mattered(&wakes, &event);
            wakes.note_for_test(&event, woke);
            if woke {
                wakes.wake.notify_one();
            }
        }
    };
    let own = notify::recommended_watcher(heard.clone()).and_then(|watcher| watching(watcher, &wakes.places));
    match own {
        Ok(watcher) => return Some(Box::new(watcher)),
        Err(e) => {
            warn!(
                name: "branches.watch_by_looking",
                error = %e,
                "The OS can't say when git changes the branches, so they're looked at instead"
            );
        }
    }
    let config = notify::Config::default().with_poll_interval(POLL_EVERY);
    match PollWatcher::new(heard, config).and_then(|watcher| watching(watcher, &wakes.places)) {
        Ok(watcher) => Some(Box::new(watcher)),
        Err(e) => {
            warn!(
                name: "branches.watch_failed",
                error = %e,
                "The branches can't be watched, so they're read every few minutes"
            );
            None
        }
    }
}

fn watching<W: Watcher>(mut watcher: W, places: &Places) -> notify::Result<W> {
    for watched in branches::watched(places).into_iter().filter(|watched| watched.directory.is_dir()) {
        let depth = if watched.deep { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
        watcher.watch(&watched.directory, depth)?;
    }
    Ok(watcher)
}

pub(super) fn mattered(wakes: &Wakes, event: &notify::Result<Event>) -> bool {
    match Told::of(event) {
        Told::LostTrack => true,
        Told::NothingWritten => false,
        Told::Changed(event) => {
            let last = wakes.last.lock();
            event.paths.iter().any(|file| branches::matters(&wakes.places, last.as_ref(), file))
        }
    }
}

async fn read(given: &Environment, worktree: &Path, wakes: &Wakes, latest: &mut Latest<Option<Branches>>) {
    match branches::read(given, worktree, &wakes.places).await {
        Ok(read) => {
            latest.tell(Some(read.branches.clone()));
            *wakes.last.lock() = Some(read);
        }
        Err(e) => {
            debug!(
                name: "branches.unread",
                worktree = %worktree.display(),
                error = e.message,
                "Couldn't read the branches"
            );
            if wakes.last.lock().is_none() {
                latest.tell(None);
            }
        }
    }
}

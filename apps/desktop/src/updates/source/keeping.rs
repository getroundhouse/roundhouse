use std::sync::Arc;

use parking_lot::Mutex;
use protocol::worker::HUB_SPEAKS;
use update_feed::{HubRelease, Running};

#[derive(Clone, Debug)]
pub(crate) struct ToKeep(Arc<Mutex<Keeping>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Keeping {
    /// The oldest worker protocol to keep, as [`Heard::workers`] says.
    workers: Option<u32>,
    hub: Hub,
}

/// The hub's database is from this release, and the next hub migrates it, so the update takes only a release that
/// updates from it as well as from the app's release.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hub {
    NotHeard,
    /// The hub is on the release it said in its status.
    Heard(String),
    /// The hub didn't start, so it's taken to be on `app`, the app's own release, so that a release that fixes a broken
    /// hub still arrives. Should the hub's database be older than the release's floor, that release's hub refuses it,
    /// as `docs/principles/versions.md` says.
    FailedToStart {
        app: String,
    },
}

impl Hub {
    fn release(&self) -> HubRelease<&str> {
        match self {
            Hub::NotHeard => HubRelease::NotHeard,
            Hub::Heard(release) | Hub::FailedToStart { app: release } => HubRelease::On(release),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heard {
    /// The oldest worker protocol among the workers the update will restart its hub with, so the update ends none of
    /// them. `None` when the restart leaves no worker running.
    pub(crate) workers: Option<u32>,
    pub(crate) hub: String,
}

impl Keeping {
    pub(super) fn running<'a>(&'a self, version: &'a str) -> Running<'a> {
        Running { version, hub: self.hub.release(), workers: self.workers }
    }
}

impl ToKeep {
    /// What to keep until the app has heard from its hub: workers as old as its own build's hub speaks, so the update
    /// crosses no break in the worker protocol, and no hub release, so it takes no release that says the oldest release
    /// it updates from. *Unconfirmed.*
    pub(crate) fn until_heard() -> Self {
        Self::oldest_at(Some(HUB_SPEAKS.oldest))
    }

    pub(crate) fn oldest_at(oldest: Option<u32>) -> Self {
        Self(Arc::new(Mutex::new(Keeping { workers: oldest, hub: Hub::NotHeard })))
    }

    pub(crate) fn now(&self) -> Keeping {
        self.0.lock().clone()
    }

    pub(crate) fn set(&self, heard: Heard) -> Kept {
        self.change(|_| Keeping { workers: heard.workers, hub: Hub::Heard(heard.hub) })
    }

    /// The workers stay as they were, since the hub may have left some running.
    pub(crate) fn failed_to_start(&self, app: &str) -> Kept {
        self.change(|was| Keeping { workers: was.workers, hub: Hub::FailedToStart { app: app.to_owned() } })
    }

    fn change(&self, to: impl FnOnce(&Keeping) -> Keeping) -> Kept {
        let mut was = self.0.lock();
        let keeping = to(&was);
        let older_workers = match (was.workers, keeping.workers) {
            (None, Some(_)) => true,
            (Some(was), Some(oldest)) => oldest < was,
            _ => false,
        };
        // A hub on an older release than before may have a database that the update it took can't migrate. What the
        // update took before the app heard from its hub updates from any release, so any hub's database takes it.
        let older_hub = !keeping.hub.release().past_every_floor_of(&was.hub.release());
        let kept = if *was == keeping {
            Kept::Same
        } else if older_workers || older_hub {
            Kept::Older
        } else {
            Kept::Newer
        };
        *was = keeping;
        kept
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    Same,
    /// Older than before, so an update that kept the last ones may not keep these.
    Older,
    /// Newer than before, so every update that kept the last ones keeps these, and a newer one may too.
    Newer,
}

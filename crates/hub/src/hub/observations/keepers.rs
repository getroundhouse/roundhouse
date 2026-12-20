use protocol::model::RunId;

use super::kept::{Changed, Said, Step, Table};
use super::kinds::Kind;
use crate::worker_link::WorkerLinkId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keeper {
    Worker(WorkerLinkId),
    /// What a run says is as of when it said it, never current, though the run goes on.
    Run(RunId),
    Hub,
}

impl Keeper {
    pub(super) fn keeps_current(self) -> bool {
        match self {
            Keeper::Worker(_) | Keeper::Hub => true,
            Keeper::Run(_) => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unkept {
    /// It stays, as of when the last keeper stopped, since what kept it would have said of any change until then, as a
    /// worker watching a worktree would.
    AsOfThen,
    /// It stays, as of its last read, since nothing said of a change since, as for what the hub reads again only now
    /// and then.
    AsOfItsLastRead,
    /// Gone, since it was only ever true of what kept it, as which build a worker is, or which tool servers a run has.
    Gone,
}

impl Unkept {
    pub(super) fn at(self, at_ms: i64) -> Unkeeping {
        match self {
            Unkept::AsOfThen => Unkeeping::AsOf(at_ms),
            Unkept::AsOfItsLastRead => Unkeeping::AsOfItsLastRead,
            Unkept::Gone => Unkeeping::Gone,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Unkeeping {
    /// It's as of the time this holds, in ms by the hub's clock, or of its last read where that's later, as one that
    /// landed since can be.
    AsOf(i64),
    AsOfItsLastRead,
    Gone,
}

impl<K: Kind> Table<K> {
    /// Another that kept it stops, so it's as its kind says once unkept, and what was read before isn't current until
    /// the next read.
    pub(super) fn kept_by(&mut self, of: &K::Of, keeper: Keeper, at_ms: i64) -> Step<K::Value> {
        let before = self.keepers.insert(of.clone(), keeper);
        if before.is_none_or(|before| before == keeper) {
            return Step::Same;
        }
        self.unkept(of, K::UNKEPT.at(at_ms))
    }

    pub(super) fn no_longer_kept_by(&mut self, of: &K::Of, keeper: Keeper, at_ms: i64) -> Step<K::Value> {
        if self.keepers.get(of) != Some(&keeper) {
            return Step::Same;
        }
        self.keepers.remove(of);
        self.unkept(of, K::UNKEPT.at(at_ms))
    }

    /// Leaves what keeps it to the caller.
    pub(super) fn unkept(&self, of: &K::Of, unkeeping: Unkeeping) -> Step<K::Value> {
        let Some(kept) = self.said(of) else { return Step::Same };
        match unkeeping {
            Unkeeping::Gone => Step::Changed(Changed::Gone),
            Unkeeping::AsOf(as_of_ms) if kept.current => {
                let at = as_of_ms.max(kept.read_at_ms);
                Step::Changed(Changed::Says(Said { current: false, as_of_ms: at, read_at_ms: at, ..kept.clone() }))
            }
            Unkeeping::AsOfItsLastRead if kept.current => {
                Step::Changed(Changed::Says(Said { current: false, as_of_ms: kept.read_at_ms, ..kept.clone() }))
            }
            Unkeeping::AsOf(_) | Unkeeping::AsOfItsLastRead => Step::Same,
        }
    }

    pub(super) fn kept_by_keeper(&self, keeper: Keeper) -> Vec<K::Of> {
        self.keepers.iter().filter(|(_, by)| **by == keeper).map(|(of, _)| of.clone()).collect()
    }

    pub(super) fn unkept_of_a_kind_gone_once_unkept(&self) -> Vec<K::Of> {
        if K::UNKEPT != Unkept::Gone || self.all_kept_current {
            return Vec::new();
        }
        self.kept.keys().filter(|of| !self.keepers.contains_key(*of)).cloned().collect()
    }
}

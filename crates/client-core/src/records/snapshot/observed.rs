//! One the client doesn't hold reads as not known.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use protocol::model::{ChangeSummary, LineCounts, Observation, ObservationKey, Observed, WorkspaceId};

use super::super::Taken;
use super::{Changes, Snapshot};

/// Each is shared with what client-core holds, since one can hold a lot, such as a workspace's changed files.
#[derive(Debug, Default)]
pub(in super::super) struct ObservationsListed {
    /// With when it was taken in, so a view can tell it changed without comparing it.
    held: HashMap<ObservationKey, (Arc<Observation>, Taken)>,
    workspaces_listed: HashSet<WorkspaceId>,
}

const NOT_KNOWN: Observed<LineCounts> = Observed::NotKnown;

const CHANGES_NOT_KNOWN: Observed<ChangeSummary> = Observed::NotKnown;

impl ObservationsListed {
    pub(in super::super) fn of(
        held: impl Iterator<Item = (Arc<Observation>, Taken)>,
        workspaces_listed: HashSet<WorkspaceId>,
    ) -> Self {
        let held = held.map(|(observation, taken)| (observation.key(), (observation, taken))).collect();
        ObservationsListed { held, workspaces_listed }
    }

    pub(super) fn all(&self, of: impl Fn(&ObservationKey) -> bool) -> impl Iterator<Item = &Observation> {
        self.held.iter().filter(move |(key, _)| of(key)).map(|(_, (observation, _))| observation.as_ref())
    }

    fn taken(&self, key: &ObservationKey) -> Option<Taken> {
        self.held.get(key).map(|(_, taken)| *taken)
    }
}

impl Snapshot {
    pub(crate) fn observation(&self, key: &ObservationKey) -> Option<&Observation> {
        self.observations.held.get(key).map(|(observation, _)| observation.as_ref())
    }

    /// In all, against its base. Not known until the hub has sent it.
    pub fn workspace_lines(&self, workspace: &WorkspaceId) -> &Observed<LineCounts> {
        let key = ObservationKey::WorkspaceLines { workspace_id: workspace.clone() };
        let Some(Observation::WorkspaceLines { lines, .. }) = self.observation(&key) else { return &NOT_KNOWN };
        lines
    }

    /// `None` where the hub hasn't listed the workspace's own level since it was followed, as for one nothing on this
    /// connection follows. Not known where the hub has read none.
    pub fn workspace_changes(&self, workspace: &WorkspaceId) -> Option<&Observed<ChangeSummary>> {
        if !self.observations.workspaces_listed.contains(workspace) {
            return None;
        }
        let key = ObservationKey::WorkspaceChanges { workspace_id: workspace.clone() };
        let Some(Observation::WorkspaceChanges { changes, .. }) = self.observation(&key) else {
            return Some(&CHANGES_NOT_KNOWN);
        };
        Some(changes)
    }
}

impl Changes<'_> {
    pub fn workspace_branches(&self, workspace: &WorkspaceId) -> bool {
        self.observation(&ObservationKey::WorkspaceBranches { workspace_id: workspace.clone() })
    }

    /// Whether `workspace`'s changes changed, or whether the hub lists its level changed.
    pub fn workspace_changes(&self, workspace: &WorkspaceId) -> bool {
        let listed = |snapshot: &Snapshot| snapshot.observations.workspaces_listed.contains(workspace);
        let key = ObservationKey::WorkspaceChanges { workspace_id: workspace.clone() };
        listed(self.now) != listed(self.then) || self.observation(&key)
    }

    pub(super) fn observation(&self, key: &ObservationKey) -> bool {
        self.now.observations.taken(key) != self.then.observations.taken(key)
    }
}

pub(super) fn said<T>(observed: &Observed<T>) -> Option<&T> {
    match observed {
        Observed::Current { value } | Observed::AsOf { value, .. } => Some(value),
        Observed::NotKnown | Observed::Unknown => None,
    }
}

pub(super) fn read<'a, T, U>(observed: &'a Observed<T>, read: impl FnOnce(&'a T) -> U) -> Observed<U> {
    match observed {
        Observed::Current { value } => Observed::Current { value: read(value) },
        Observed::AsOf { value, as_of_ms } => Observed::AsOf { value: read(value), as_of_ms: *as_of_ms },
        Observed::NotKnown => Observed::NotKnown,
        Observed::Unknown => Observed::Unknown,
    }
}

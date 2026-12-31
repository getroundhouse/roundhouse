//! One the client doesn't hold reads as not known.

use std::collections::HashMap;
use std::sync::Arc;

use protocol::model::{ChangeSummary, LineCounts, Observation, ObservationKey, Observed, WorkspaceId};

use super::super::Taken;
use super::{Changes, Snapshot};

/// Each is shared with what client-core holds, since one can hold a lot, such as a model catalog.
#[derive(Debug, Default)]
pub(in super::super) struct ObservationsListed {
    /// With when it was taken in, so a view can tell it changed without comparing it.
    held: HashMap<ObservationKey, (Arc<Observation>, Taken)>,
}

const NOT_KNOWN: Observed<LineCounts> = Observed::NotKnown;

impl ObservationsListed {
    pub(in super::super) fn of(held: impl Iterator<Item = (Arc<Observation>, Taken)>) -> Self {
        let held = held.map(|(observation, taken)| (observation.key(), (observation, taken))).collect();
        ObservationsListed { held }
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
        self.workspace(workspace).map_or(&NOT_KNOWN, |row| &row.lines)
    }

    /// None until the pane has received its first detail.
    pub fn workspace_changes(&self, workspace: &WorkspaceId) -> Option<&Observed<ChangeSummary>> {
        Some(&self.workspace_detail(workspace)?.changes)
    }

    /// The hub offers comparisons. A worker carried over from an earlier build can still answer `Unsupported`.
    pub fn can_compare(&self, workspace: &WorkspaceId) -> bool {
        self.workspace_detail(workspace).is_some_and(|detail| detail.can_compare == Some(true))
    }
}

impl Changes<'_> {
    /// A range follows its PRs across a reorder, and resets if the workspace moves to a different branch.
    pub fn comparison(&self, id: &WorkspaceId) -> bool {
        self.now.workspace(id).map(|w| &w.branch) != self.then.workspace(id).map(|w| &w.branch)
            || self.workspace_branches(id)
            || (self.detail_changed(id)
                && (self.now.can_compare(id) != self.then.can_compare(id)
                    || self.now.workspace_detail(id).and_then(|d| d.base_ref.as_ref())
                        != self.then.workspace_detail(id).and_then(|d| d.base_ref.as_ref())
                    || self.now.workspace_pull_request(id) != self.then.workspace_pull_request(id)))
    }

    pub fn workspace_branches(&self, workspace: &WorkspaceId) -> bool {
        self.detail_changed(workspace)
            && self.now.workspace_detail(workspace).map(|v| &v.branches)
                != self.then.workspace_detail(workspace).map(|v| &v.branches)
    }

    pub fn workspace_changes(&self, workspace: &WorkspaceId) -> bool {
        self.detail_changed(workspace)
            && self.now.workspace_changes(workspace) != self.then.workspace_changes(workspace)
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

#[cfg(test)]
#[test]
fn an_older_hub_still_shows_watched_changes_without_offering_comparisons() {
    use protocol::client::workspaces::WorkspaceDetail;

    use crate::records::HubRecords;

    let mut held = HubRecords::default();
    let mut detail = WorkspaceDetail::from(protocol::fixtures::workspace("w"));
    let id = detail.id.clone();
    assert!(!held.snapshot().can_compare(&id));

    detail.can_compare = Some(true);
    held.apply_detail(detail.clone().into());
    assert!(held.snapshot().can_compare(&id));

    detail.can_compare = None;
    detail.changes = Observed::Current { value: ChangeSummary::new("base".into(), Vec::new()) };
    let earlier = rrpc::encode(&detail).unwrap();
    held.apply_detail(rrpc::decode::<WorkspaceDetail>(&earlier).unwrap().into());
    let snapshot = held.snapshot();
    assert!(!snapshot.can_compare(&id));
    assert_eq!(snapshot.workspace_changes(&id), Some(&detail.changes));
}

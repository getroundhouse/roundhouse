use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use protocol::client::chat_lists::{WorkspaceIndex, WorkspaceRow};
use protocol::client::workspaces::{WorkspaceDetail, WorkspaceTerminals};
use protocol::model::WorkspaceId;
use rrpc::Error;

use super::{HubRecords, Snapshot};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkspaceErrors {
    pub(crate) directory: Option<Error>,
    pub(crate) details: HashMap<WorkspaceId, Error>,
    pub(crate) terminals: HashMap<WorkspaceId, Error>,
}

pub(super) type Terminals = HashMap<WorkspaceId, Arc<WorkspaceTerminals>>;
/// Absent while opening. An expired read means the workspace is missing.
pub(super) type Details = HashMap<WorkspaceId, Option<Arc<WorkspaceDetail>>>;

#[derive(Debug)]
pub(super) struct Directory {
    index: Arc<WorkspaceIndex>,
    order: Arc<Vec<usize>>,
    oldest: OnceLock<Vec<Arc<WorkspaceRow>>>,
}

impl Directory {
    pub(super) fn row(&self, id: &WorkspaceId) -> Option<&Arc<WorkspaceRow>> {
        self.index.shared(id)
    }
}

impl HubRecords {
    pub fn apply_workspaces(&mut self, index: Arc<WorkspaceIndex>) -> bool {
        if self.directory.as_ref().is_some_and(|held| Arc::ptr_eq(&held.index, &index)) {
            return false;
        }
        // A badge change replaces one row but keeps its position in both orders.
        let same_order = self.directory.as_ref().filter(|old| {
            let before = &old.index.workspaces;
            before.len() == index.workspaces.len()
                && before.iter().zip(&index.workspaces).all(|(a, b)| Arc::ptr_eq(a, b) || a.oldest_first(b).is_eq())
        });
        let order = same_order.map_or_else(
            || {
                let rows = &index.workspaces;
                let mut order: Vec<_> = (0..rows.len()).collect();
                order.sort_unstable_by(|&a, &b| rows[a].oldest_first(&rows[b]));
                Arc::new(order)
            },
            |old| old.order.clone(),
        );
        self.directory = Some(Arc::new(Directory { index, order, oldest: OnceLock::new() }));
        true
    }

    pub fn apply_detail(&mut self, detail: Arc<WorkspaceDetail>) -> bool {
        if self.details.get(&detail.id).is_some_and(|old| old.as_ref().is_some_and(|old| Arc::ptr_eq(old, &detail))) {
            return false;
        }
        Arc::make_mut(&mut self.details).insert(detail.id.clone(), Some(detail));
        true
    }

    pub(crate) fn expire_detail(&mut self, id: &WorkspaceId) -> bool {
        if self.details.get(id).is_some_and(Option::is_none) {
            return false;
        }
        Arc::make_mut(&mut self.details).insert(id.clone(), None);
        true
    }

    pub(crate) fn forget_detail(&mut self, id: &WorkspaceId) -> bool {
        self.details.contains_key(id) && Arc::make_mut(&mut self.details).remove(id).is_some()
    }

    pub fn apply_terminals(&mut self, list: Arc<WorkspaceTerminals>) -> bool {
        if self.terminals.get(&list.id).is_some_and(|old| Arc::ptr_eq(old, &list)) {
            return false;
        }
        Arc::make_mut(&mut self.terminals).insert(list.id.clone(), list);
        true
    }

    pub(crate) fn forget_terminals(&mut self, id: &WorkspaceId) -> bool {
        self.terminals.contains_key(id) && Arc::make_mut(&mut self.terminals).remove(id).is_some()
    }

    pub(crate) fn workspace_errors(&mut self, errors: WorkspaceErrors) -> bool {
        if *self.workspace_errors == errors {
            return false;
        }
        self.workspace_errors = Arc::new(errors);
        true
    }

    pub(crate) fn forget_directory(&mut self) -> bool {
        self.directory.take().is_some()
    }
}

impl Snapshot {
    pub fn directory_error(&self) -> Option<Error> {
        self.workspace_errors.directory
    }

    pub fn workspace_detail_error(&self, id: &WorkspaceId) -> Option<Error> {
        self.workspace_errors.details.get(id).copied()
    }

    pub fn terminals_error(&self, id: &WorkspaceId) -> Option<Error> {
        self.workspace_errors.terminals.get(id).copied()
    }

    pub fn workspaces_loaded(&self) -> bool {
        self.directory.is_some()
    }

    /// Oldest first, including archived workspaces. The empty slice alone doesn't establish absence.
    pub fn workspaces(&self) -> &[Arc<WorkspaceRow>] {
        let Some(directory) = &self.directory else { return &[] };
        directory
            .oldest
            .get_or_init(|| directory.order.iter().map(|&i| directory.index.workspaces[i].clone()).collect())
    }

    pub fn workspace(&self, id: &WorkspaceId) -> Option<&WorkspaceRow> {
        self.directory.as_ref()?.index.get(id)
    }

    pub fn workspace_detail(&self, id: &WorkspaceId) -> Option<&WorkspaceDetail> {
        self.details.get(id)?.as_deref()
    }

    pub fn workspace_missing(&self, id: &WorkspaceId) -> bool {
        self.details.get(id).is_some_and(Option::is_none)
    }
}

#[cfg(test)]
#[test]
fn activity_keeps_the_order_and_a_replacement_baseline_can_change_it() {
    use protocol::client::chat_lists::WorkspaceChange;
    use rrpc::Apply;

    let mut held = HubRecords::default();
    let mut a = protocol::fixtures::workspace_row("a");
    let b = protocol::fixtures::workspace_row("b");
    a.created_at_ms = b.created_at_ms + 1;
    let mut index = WorkspaceIndex { workspaces: vec![a.clone().into(), b.into()] };
    held.apply_workspaces(index.clone().into());
    let first = held.snapshot();
    assert_eq!(first.workspaces()[1].id, a.id);

    a.activity.unread = 1;
    index.apply(WorkspaceChange::Activity { id: a.id.clone(), activity: a.activity.clone() }, 1).unwrap();
    held.apply_workspaces(index.clone().into());
    let next = held.snapshot();
    assert!(Arc::ptr_eq(&first.directory.as_ref().unwrap().order, &next.directory.as_ref().unwrap().order));
    assert!(Arc::ptr_eq(&first.workspaces()[0], &next.workspaces()[0]));
    assert_eq!(first.workspaces()[1].activity.unread, 0);
    assert_eq!(next.workspaces()[1].activity.unread, 1);

    a.created_at_ms -= 2;
    index.apply(WorkspaceChange::Put(a.clone().into()), 2).unwrap();
    held.apply_workspaces(index.into());
    assert_eq!(held.snapshot().workspaces()[0].id, a.id);
}

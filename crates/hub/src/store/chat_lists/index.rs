use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::chat_lists::{Expiration, WorkspaceChange, WorkspaceIndex, WorkspaceRow};
use protocol::model::{ChatId, WorkspaceId, WorkspaceStatus};
use tokio::sync::{broadcast, watch};

use super::super::{Scan, Store, StoreError};

type Rows = BTreeMap<WorkspaceId, Arc<WorkspaceRow>>;

#[derive(Default)]
struct Dirty {
    stored: Stored,
    observations: HashSet<WorkspaceId>,
}

#[derive(Default)]
pub(super) struct Stored {
    pub(super) workspaces: HashSet<WorkspaceId>,
    pub(super) activity: HashSet<WorkspaceId>,
}

/// Readers share both the initial scan and subsequent refreshes. Dropping the last one discards the index.
/// Writers only name the affected workspace. They never wait for SQLite readers or a client.
pub(crate) struct Index {
    rows: Mutex<Option<Rows>>,
    dirty: Mutex<Dirty>,
    wake: watch::Sender<()>,
    updates: broadcast::Sender<WorkspaceChange>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            rows: Mutex::default(),
            dirty: Mutex::default(),
            wake: watch::Sender::new(()),
            updates: broadcast::Sender::new(512),
        }
    }
}

impl Index {
    pub(super) fn changed(&self, id: &WorkspaceId, activity: bool) {
        let mut dirty = self.dirty.lock();
        if activity {
            dirty.stored.activity.insert(id.clone());
        }
        if dirty.stored.workspaces.insert(id.clone()) {
            self.wake.send_replace(());
        }
    }

    pub(super) fn observations_changed(&self, id: &WorkspaceId) {
        if self.dirty.lock().observations.insert(id.clone()) {
            self.wake.send_replace(());
        }
    }

    /// Polling can skip a turn while a reader is refreshing the directory. The next turn sees the new rows.
    pub(crate) fn listed(&self, status: WorkspaceStatus) -> Vec<Arc<WorkspaceRow>> {
        let Some(rows) = self.rows.try_lock() else { return Vec::new() };
        let Some(rows) = rows.as_ref() else { return Vec::new() };
        rows.values().filter(|row| row.status == status).cloned().collect()
    }

    pub(crate) fn waiting(&self) -> watch::Receiver<()> {
        self.wake.subscribe()
    }

    pub(crate) fn snapshot(
        &self,
        store: &Store,
        scan: &Scan,
        expiry: impl Fn(&WorkspaceId, &ChatId) -> Option<Expiration>,
        observations: impl Fn(&mut WorkspaceRow),
    ) -> Result<(WorkspaceIndex, broadcast::Receiver<WorkspaceChange>), StoreError> {
        let mut held =
            self.rows.try_lock_until(scan.until().ok_or(StoreError::ListExpired)?).ok_or(StoreError::ListExpired)?;
        let rows = if let Some(rows) = held.as_mut() {
            self.refresh(store, scan, rows, expiry, observations)?;
            rows
        } else {
            *self.dirty.lock() = Dirty::default();
            let stored = store.workspace_rows(scan, None, expiry)?;
            let mut rows = Rows::new();
            for (id, mut row) in stored {
                scan.check()?;
                observations(&mut row);
                rows.insert(id, Arc::new(row));
            }
            held.insert(rows)
        };
        Ok((WorkspaceIndex { workspaces: rows.values().cloned().collect() }, self.updates.subscribe()))
    }

    pub(crate) fn refresh_changed(
        &self,
        store: &Store,
        scan: &Scan,
        expiry: impl Fn(&WorkspaceId, &ChatId) -> Option<Expiration>,
        observations: impl Fn(&mut WorkspaceRow),
    ) -> Result<(), StoreError> {
        let mut held =
            self.rows.try_lock_until(scan.until().ok_or(StoreError::ListExpired)?).ok_or(StoreError::ListExpired)?;
        if let Some(rows) = held.as_mut() {
            self.refresh(store, scan, rows, expiry, observations)?;
        }
        Ok(())
    }

    fn refresh(
        &self,
        store: &Store,
        scan: &Scan,
        rows: &mut Rows,
        expiry: impl Fn(&WorkspaceId, &ChatId) -> Option<Expiration>,
        observations: impl Fn(&mut WorkspaceRow),
    ) -> Result<(), StoreError> {
        let Dirty { mut stored, observations: mut observed } = std::mem::take(&mut *self.dirty.lock());
        if !stored.workspaces.is_empty() {
            // A workspace can arrive with chats already in it.
            stored.activity.extend(stored.workspaces.iter().filter(|id| !rows.contains_key(*id)).cloned());
            let mut read = match store.workspace_rows(scan, Some(&stored), expiry) {
                Ok(read) => read,
                Err(error) => {
                    let mut pending = self.dirty.lock();
                    pending.stored.workspaces.extend(stored.workspaces);
                    pending.stored.activity.extend(stored.activity);
                    pending.observations.extend(observed);
                    self.wake.send_replace(());
                    return Err(error);
                }
            };
            for id in stored.workspaces {
                let Some(mut row) = read.remove(&id) else {
                    if rows.remove(&id).is_some() {
                        let _ = self.updates.send(WorkspaceChange::Remove(id));
                    }
                    continue;
                };
                if !stored.activity.contains(&id)
                    && let Some(old) = rows.get(&id)
                {
                    row.activity.clone_from(&old.activity);
                }
                if let Some(old) = rows.get_mut(&id)
                    && old.rev == row.rev
                    && !observed.contains(&id)
                {
                    if old.activity != row.activity {
                        Arc::make_mut(old).activity = row.activity.clone();
                        let _ = self.updates.send(WorkspaceChange::Activity { id, activity: row.activity });
                    }
                    continue;
                }
                observed.remove(&id);
                observations(&mut row);
                self.put(rows, id, row);
            }
        }
        // A worker or GitHub refresh alone never needs a SQLite read.
        for id in observed {
            if let Some(old) = rows.get(&id) {
                let mut row = old.as_ref().clone();
                observations(&mut row);
                self.put(rows, id, row);
            }
        }
        Ok(())
    }

    fn put(&self, rows: &mut Rows, id: WorkspaceId, mut row: WorkspaceRow) {
        if let Some(old) = rows.get_mut(&id) {
            // A saved comment draft changes the revision needed for archive edits, but no visible fields.
            let rev = std::mem::replace(&mut row.rev, old.rev);
            if **old == row {
                if rev != old.rev {
                    Arc::make_mut(old).rev = rev;
                    let _ = self.updates.send(WorkspaceChange::Revision { id, rev });
                }
                return;
            }
            row.rev = rev;
        }
        let row = Arc::new(row);
        rows.insert(id, row.clone());
        let _ = self.updates.send(WorkspaceChange::Put(row));
    }
}

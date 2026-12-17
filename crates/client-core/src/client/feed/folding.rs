use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::Reply;
use protocol::model::{Record, RecordKey, Rev};

use super::super::follow::{Following, Reach};
use crate::Connection;
use crate::records::HubRecords;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Every attached feed applied this revision or a later change to the same record.
    Applied,
    /// The save succeeded but local readers could not confirm it within the wait.
    Unconfirmed,
}

#[derive(Default)]
pub(in super::super) struct Folding {
    into: Mutex<Vec<Reach<HubRecords>>>,
    origin: Arc<()>,
}

impl Folding {
    pub(super) fn attach(&self, records: &mut HubRecords) {
        records.origin = Arc::downgrade(&self.origin);
    }

    pub(super) fn owns(&self, records: &HubRecords) -> bool {
        records.origin.ptr_eq(&Arc::downgrade(&self.origin))
    }

    pub(super) fn reach(&self, records: &Following<HubRecords>) {
        let mut into = self.into.lock();
        if !into.iter().any(|reach| reach.reaches(records)) {
            into.push(records.reach());
        }
    }

    pub(in super::super) fn disconnected(&self) {
        for reader in self.into.lock().iter() {
            reader.change(|records| {
                records.applied.notify_all();
                false
            });
        }
    }

    pub(in super::super) fn visibility(
        &self,
        connection: &Connection,
        key: &RecordKey,
        rev: Rev,
        deadline: Instant,
    ) -> Visibility {
        let readers = self.into.lock().clone();
        let applied = readers.iter().all(|reader| {
            reader.wait_until(
                |records| records.applied.clone(),
                deadline,
                |records| {
                    if !self.owns(records) {
                        return Some(false);
                    }
                    if records.covers(key, rev) {
                        return Some(true);
                    }
                    connection.is_disconnected().then_some(false)
                },
            )
        });
        if applied { Visibility::Applied } else { Visibility::Unconfirmed }
    }
}

impl Connection {
    /// A copy keeps whichever of the reply and what the feed tells of is newer, so it doesn't matter which comes first.
    pub(in super::super) fn fold(&self, response: &impl Reply) {
        let mut carried = response.records();
        if self.application_client().is_some() {
            carried.retain(|record| !matches!(record, Record::ModelList(_)));
        }
        if carried.is_empty() {
            return;
        }
        self.inner.folding.into.lock().retain(|reach| {
            reach.change(|records| {
                if !self.inner.folding.owns(records) {
                    return false;
                }
                let mut changed = false;
                for record in &carried {
                    changed |= records.apply_record(record.clone());
                }
                changed
            })
        });
    }
}

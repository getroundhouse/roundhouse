use parking_lot::Mutex;
use protocol::client::Reply;
use protocol::model::Record;

use super::super::Connection;
use super::super::follow::{Following, Reach};
use crate::records::HubRecords;

#[derive(Default)]
pub(in super::super) struct Folding {
    into: Mutex<Vec<Reach<HubRecords>>>,
}

impl Folding {
    pub(super) fn reach(&self, records: &Following<HubRecords>) {
        let mut into = self.into.lock();
        if !into.iter().any(|reach| reach.reaches(records)) {
            into.push(records.reach());
        }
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
                let mut changed = false;
                for record in &carried {
                    changed |= records.apply_record(record.clone());
                }
                changed
            })
        });
    }
}

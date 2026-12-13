use parking_lot::Mutex;
use protocol::client::Reply;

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

    /// A copy keeps whichever of the reply and what the feed tells of is newer, so it doesn't matter which comes first.
    pub(in super::super) fn fold(&self, response: &impl Reply) {
        let carried = response.records();
        if carried.is_empty() {
            return;
        }
        self.into.lock().retain(|reach| {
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

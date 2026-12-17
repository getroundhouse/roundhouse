use std::sync::Arc;

use protocol::client::updates::{Check, Reading, UpdateStatus};
use protocol::model::{Observation, ObservationKey, Observed, Rev};

use crate::records::{HubRecords, Snapshot};
use crate::{Connection, ListWatch, Result};

impl Connection {
    /// One finite reading on the same connection that can confirm the release.
    pub fn update_status(&self) -> Result<UpdateStatus> {
        match self.list_snapshot(None) {
            Err(rrpc::Error::Unsupported) => {}
            result => return Ok(result?),
        }
        // Goes at client protocol 7. Earlier service hubs only publish the record and observation.
        let mut records = HubRecords::default();
        records.apply_list(self.records()?);
        Ok(records.snapshot().updates())
    }
}

impl ListWatch<UpdateStatus> {
    /// Never offer an update from a stale connection.
    pub fn updates(&self, records: &Snapshot) -> Option<Arc<UpdateStatus>> {
        match self.current() {
            Ok(Some(status)) if status.fresh => Some(status.value),
            // Goes at client protocol 7 with the records feed.
            Err(rrpc::Error::Unsupported) => Some(Arc::new(records.updates())),
            Ok(_) | Err(_) => None,
        }
    }
}

impl Snapshot {
    fn updates(&self) -> UpdateStatus {
        let Some(update) = self.hub_update() else {
            return UpdateStatus { through: Rev::default(), check: Check::NotChecked, attempt: None };
        };
        let at_ms = update.looked_at_ms;
        let reading = match self.observation(&ObservationKey::ReleaseOffered) {
            Some(Observation::ReleaseOffered { offered, .. }) => match offered {
                Observed::Current { value } => Some(Reading { at_ms, version: value.version.clone() }),
                Observed::AsOf { value, as_of_ms } => {
                    Some(Reading { at_ms: *as_of_ms, version: value.version.clone() })
                }
                Observed::NotKnown | Observed::Unknown => None,
            },
            _ => None,
        };
        let check = match &update.problem {
            Some(reason) => Check::Failed { at_ms, reason: reason.clone(), previous: reading },
            None => Check::Checked(reading.unwrap_or(Reading { at_ms, version: None })),
        };
        UpdateStatus { through: update.rev, check, attempt: update.attempt.clone() }
    }
}

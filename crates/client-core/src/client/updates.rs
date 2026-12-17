use std::sync::Arc;

use protocol::client::updates::{Check, Reading, UpdateStatus};
use protocol::model::{Observation, ObservationKey, Observed, Rev};

use crate::records::{HubRecords, Snapshot};
use crate::{Connection, ListWatch, Result};

impl Connection {
    /// One finite reading on the same connection that can confirm the release.
    pub fn update_status(&self) -> Result<UpdateStatus> {
        if self.application_client().is_some() {
            return Ok(self.list_snapshot(None)?);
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

#[cfg(test)]
mod tests {
    use std::task::{Context, Waker};

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;

    use crate::stand_in_hub::{Does, StandIn};

    struct Refused;

    impl rrpc::Link for Refused {
        fn identity(&self, _: Option<Vec<u8>>) -> rrpc::Result<rrpc::OperationId> {
            panic!("a snapshot has no operation ID")
        }

        fn enqueue(&self, _: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
            panic!("expected a snapshot")
        }

        fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
            assert_eq!(request.method.name, "HubUpdates.current");
            assert!(!request.watching);
            Box::pin(async { Err(rrpc::Error::Unsupported) })
        }
    }

    #[test]
    fn an_unsupported_update_read_on_seven_never_asks_the_companion_for_records() {
        let (client, heard) = StandIn::default().dialed_as("cli").connect_pipe("cli", |_| Does::HangsUp).unwrap();
        client
            .use_client_seven(ClientToHub::client(Refused), |mut read| {
                assert!(read.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
                Ok(Box::new(()))
            })
            .unwrap();

        let result = client.update_status();

        assert!(heard.try_iter().all(|call| matches!(call, ClientRequest::Hello(_))));
        assert!(result.unwrap_err().is_unsupported());
    }
}

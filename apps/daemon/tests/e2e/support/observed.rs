use std::collections::HashMap;
use std::time::Instant;

use client_core::{Connection, Subscription, SubscriptionItem};
use protocol::client::HubNotice;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::Subject;
use protocol::model::{Branches, Observation, ObservationKey, Observed, WorkspaceId};

use super::test_daemon::TIMEOUT;

pub(crate) struct Observing {
    followed: Subscription,
    held: HashMap<ObservationKey, Observation>,
}

impl Observing {
    pub(crate) fn at(client: &Connection, level: Subject) -> Self {
        Self { followed: client.follow(level).unwrap(), held: HashMap::new() }
    }

    /// Fails the test after [`TIMEOUT`].
    pub(crate) fn until<T>(
        &mut self,
        what: &str,
        pick: impl Fn(&Observation) -> Option<T>,
        holds: impl Fn(Option<&T>) -> bool,
    ) -> Option<T> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let now = self.held.values().find_map(&pick);
            if holds(now.as_ref()) {
                return now;
            }
            let left = deadline.checked_duration_since(Instant::now()).unwrap_or_else(|| panic!("waiting for {what}"));
            let item = self.followed.items.recv_timeout(left).unwrap_or_else(|_| panic!("waiting for {what}"));
            self.take(item);
        }
    }

    fn take(&mut self, item: SubscriptionItem) {
        match item {
            SubscriptionItem::Listed(listed) => {
                let observations = match *listed {
                    Listed::Hub(records) => records.observations,
                    Listed::Workspace(listed) => listed.observations,
                    Listed::Session(records) => records.observations,
                    Listed::Reference(listed) => listed.observations,
                    Listed::Proposal(_) | Listed::Unknown => Vec::new(),
                };
                self.held = observations.into_iter().map(|observation| (observation.key(), observation)).collect();
            }
            SubscriptionItem::Notice(notice) => match *notice {
                HubNotice::Observation(observation) => {
                    self.held.insert(observation.key(), observation);
                }
                HubNotice::ObservationRemoved { observation, .. } => {
                    self.held.remove(&observation);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

pub(crate) fn known<T>(observed: &Observed<T>) -> Option<&T> {
    match observed {
        Observed::Current { value } | Observed::AsOf { value, .. } => Some(value),
        Observed::NotKnown | Observed::Unknown => None,
    }
}

pub(crate) fn branches_once(
    client: &Connection,
    id: &WorkspaceId,
    what: &str,
    holds: impl Fn(Option<&Branches>) -> bool,
) -> Option<Branches> {
    let branches = |observation: &Observation| match observation {
        Observation::WorkspaceBranches { workspace_id, branches, .. } if workspace_id == id => known(branches).cloned(),
        _ => None,
    };
    Observing::at(client, Subject::Workspace { id: id.clone() }).until(what, branches, holds)
}

pub(crate) fn at_the_hub<T>(client: &Connection, pick: impl Fn(&Observation) -> Option<T>) -> Option<T> {
    client.records().unwrap().observations.iter().find_map(pick)
}

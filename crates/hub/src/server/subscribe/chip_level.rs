use std::sync::Arc;

use protocol::client::ApiError;
use protocol::client::listed::{Listed, ReferenceObservations};
use protocol::model::{Level, ProposalId, ReferenceAsk};
use tokio::sync::mpsc;

use super::notices::{forward, send_listed};
use super::starting::Feeding;
use crate::hub::Hub;
use crate::server::{Closer, Outgoing};

pub(super) enum Chip {
    Reference(ReferenceAsk),
    Proposal(ProposalId),
}

impl Chip {
    fn level(&self) -> Level {
        match self {
            Self::Reference(reference) => Level::Reference { reference: reference.clone() },
            Self::Proposal(id) => Level::Proposal { id: id.clone() },
        }
    }

    async fn listed(&self, hub: &Hub) -> Result<Listed, ApiError> {
        match self {
            Self::Reference(reference) => {
                let (observations, rev) = hub.observations_at(&self.level()).await?;
                Ok(Listed::Reference(ReferenceObservations { reference: reference.clone(), observations, rev }))
            }
            Self::Proposal(id) => {
                let id = id.clone();
                hub.blocking(move |store| store.list_proposal(id)).await.map(Listed::Proposal)
            }
        }
    }

    pub(super) async fn feeding(
        self,
        hub: &Arc<Hub>,
        subscription_id: u64,
        frames: mpsc::Sender<Outgoing>,
        closer: Closer,
    ) -> Result<Feeding, ApiError> {
        // Subscribe before reading so an edit made during the read reaches the chip too.
        let feed = hub.subscribe_feed();
        let first = self.listed(hub).await?;
        let hub = hub.clone();
        Ok(Box::pin(async move {
            if send_listed(&frames, subscription_id, first).await {
                forward(feed, &self.level(), subscription_id, &frames, &closer, || self.listed(&hub)).await;
            }
        }))
    }
}

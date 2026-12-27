use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::HEXLOWER;
use public_address::{CertificateRequest, HubName};
use serde::{Deserialize, Serialize};

use crate::{CertificateId, ChangeId, Day, Network, OrderUrl};

/// What the function remembers between requests.
pub trait Table: Sync {
    /// `None` for a hub that's never had an address.
    fn known(&self, hub: HubName) -> impl Future<Output = anyhow::Result<Option<Known>>> + Send;

    /// Notes when a hub's request was sent. Gives `false`, and notes nothing, unless it's later than any noted before.
    fn note_request(&self, hub: HubName, sent_at_ms: u64) -> impl Future<Output = anyhow::Result<bool>> + Send;

    fn save_order(&self, hub: HubName, order: &Order) -> impl Future<Output = anyhow::Result<()>> + Send;

    fn save_certificate(&self, hub: HubName, id: &CertificateId) -> impl Future<Output = anyhow::Result<()>> + Send;

    /// Counts a new hub from a network, and gives how many there have been that day.
    fn count_new_hub(&self, from: Network, day: Day) -> impl Future<Output = anyhow::Result<u32>> + Send;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Set by a person, to refuse the hub an address.
    pub blocked: bool,
    /// The last certificate ordered.
    pub order: Option<Order>,
    /// The last certificate issued.
    pub certificate: Option<CertificateId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub url: OrderUrl,
    pub request: RequestHash,
    pub ordered_at_ms: u64,
    /// The change that set the record Let's Encrypt has to find, once it's made.
    pub record: Option<ChangeId>,
    pub failed: bool,
}

/// The hash of the certificate request an order is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestHash(String);

impl RequestHash {
    pub fn of(request: &CertificateRequest) -> Self {
        Self(HEXLOWER.encode(digest(&SHA256, &request.0).as_ref()))
    }
}

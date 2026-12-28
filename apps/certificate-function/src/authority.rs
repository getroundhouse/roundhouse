use public_address::CertificateRequest;
use serde::{Deserialize, Serialize};

use crate::Stopped;

/// Let's Encrypt, which keeps each order's progress, so the function only has to remember its URL.
pub trait Authority: Sync {
    /// Orders one certificate for all of a hub's hostnames. Let's Encrypt takes another order for the same ones as a
    /// renewal, and doesn't count it against the domain's limit.
    fn order(&self, hostnames: &[String]) -> impl Future<Output = Result<OrderUrl, Stopped>> + Send;

    fn progress(&self, order: &OrderUrl) -> impl Future<Output = Result<Progress, Stopped>> + Send;

    /// Says the record an order needs is there to be looked at, for each hostname that isn't proved yet.
    fn record_is_there(&self, order: &OrderUrl) -> impl Future<Output = Result<(), Stopped>> + Send;

    fn finish(
        &self,
        order: &OrderUrl,
        request: &CertificateRequest,
    ) -> impl Future<Output = Result<(), Stopped>> + Send;

    fn certificate(&self, order: &OrderUrl) -> impl Future<Output = Result<String, Stopped>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderUrl(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Let's Encrypt has to find all of these in the hub's `_acme-challenge` record, one for each hostname. A wildcard
    /// is looked for where the name it's under is.
    NeedsRecord(Vec<String>),
    /// Let's Encrypt is looking at the record or making the certificate.
    Waiting,
    /// It takes the certificate request now.
    Ready,
    Issued,
    /// The order is over, for this reason.
    Failed(String),
}

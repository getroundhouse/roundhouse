use public_address::CertificateRequest;
use serde::{Deserialize, Serialize};

/// Let's Encrypt, which keeps each order's progress, so the function only has to remember its URL.
pub trait Authority: Sync {
    /// Orders one certificate for all of a hub's hostnames, in place of an earlier one if the hub has had one. Let's
    /// Encrypt doesn't count a replacement against its limits.
    fn order(
        &self,
        hostnames: &[String],
        replaces: Option<&CertificateId>,
    ) -> impl Future<Output = Result<OrderUrl, AuthorityError>> + Send;

    fn progress(&self, order: &OrderUrl) -> impl Future<Output = Result<Progress, AuthorityError>> + Send;

    /// Says the record an order needs is there to be looked at, for each hostname that isn't proved yet.
    fn record_is_there(&self, order: &OrderUrl) -> impl Future<Output = Result<(), AuthorityError>> + Send;

    fn finish(
        &self,
        order: &OrderUrl,
        request: &CertificateRequest,
    ) -> impl Future<Output = Result<(), AuthorityError>> + Send;

    fn certificate(&self, order: &OrderUrl) -> impl Future<Output = Result<Issued, AuthorityError>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderUrl(pub String);

/// What names a certificate when ordering its replacement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CertificateId(pub String);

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issued {
    /// The certificate and those that vouch for it, in PEM.
    pub chain: String,
    pub id: CertificateId,
}

#[derive(thiserror::Error, Debug)]
pub enum AuthorityError {
    #[error("Let's Encrypt's limit is reached: {0}")]
    Limited(String),
    #[error("Let's Encrypt refused the certificate request: {0}")]
    BadRequest(String),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

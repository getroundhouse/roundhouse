use std::path::Path;
use std::time::Duration;

use connection_iroh::SecretKey;
use fetching::{FetchError, Fetcher};
use public_address::{Address, Answer, HubName, NameKeyFailed, Refusal, SignedRequest, SigningFailed};
use tracing::info;

use crate::certificate::{BadCertificate, Certificate, Order};
use crate::kept::{Kept, KeptFailed, KeptFile};

/// API Gateway ends a request to the function after 30 seconds, so the hub always hears how one ended.
const ANSWERED_WITHIN: Duration = Duration::from_secs(35);

/// A certificate with those that vouch for it takes about 5 kB.
const ANSWER_LIMIT: u64 = 256 * 1024;

/// How long after asking for DNS records the hub can be sure that request has ended, even if it never heard so. The
/// function gives up after 29 seconds.
const ENDED_WITHIN: Duration = Duration::from_mins(1);

/// How often the hub asks while nothing changes. That puts back a DNS record that's gone, and renews the certificate.
const DAILY: Duration = Duration::from_hours(24);

/// The time in milliseconds since 1970, which tests set.
pub(crate) type NowMs = Box<dyn Fn() -> i64 + Send + Sync>;

/// The hub's address as the certificate function has it, and what the hub keeps of that. Each call is blocking, and the
/// hub waits for one to end before the next, as [`SignedRequest`] says to.
pub(crate) struct Registration {
    kept: KeptFile,
    function: String,
    domain: String,
    now_ms: NowMs,
    fetcher: Fetcher,
}

/// What the entrance needs.
pub(crate) struct Shown {
    pub(crate) hub: HubName,
    pub(crate) key: SecretKey,
    pub(crate) certificate: Certificate,
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum Failed {
    #[error(transparent)]
    Kept(#[from] KeptFailed),
    #[error(transparent)]
    NameKey(#[from] NameKeyFailed),
    #[error("making a certificate request: {0}")]
    Order(#[from] rcgen::Error),
    #[error(transparent)]
    Signing(#[from] SigningFailed),
    #[error(transparent)]
    Unanswered(#[from] FetchError),
    #[error("the certificate function answered {status}, with nothing this build reads")]
    Answered { status: u16 },
    #[error("the certificate function refused: {0:?}")]
    Refused(Refusal),
    #[error("the certificate function's answer doesn't fit what it was asked")]
    Unfit,
    #[error(transparent)]
    Certificate(#[from] BadCertificate),
}

impl Registration {
    pub(crate) fn new(data_dir: &Path, function: String, domain: String, now_ms: NowMs) -> Self {
        Self { kept: KeptFile::in_dir(data_dir), function, domain, now_ms, fetcher: Fetcher::new(ANSWERED_WITHIN) }
    }

    pub(crate) fn domain(&self) -> &str {
        &self.domain
    }

    /// `None` until the hub has its first certificate.
    pub(crate) fn shown(&self) -> Result<Option<Shown>, Failed> {
        let Some(kept) = self.kept.read()? else { return Ok(None) };
        let (hub, key) = (kept.name_key()?.public().hub(), kept.iroh_key());
        Ok(kept.certificate.map(|certificate| Shown { hub, key, certificate }))
    }

    /// Asks once for the hub's DNS records, and for a certificate if it needs one. Returns how long to wait before
    /// calling this again.
    pub(crate) fn turn_on(&self) -> Result<Duration, Failed> {
        let mut kept = self.kept.read_or_new()?;
        let needs_certificate = match &kept.certificate {
            Some(certificate) => certificate.renew_at_ms()? <= (self.now_ms)(),
            None => true,
        };
        if needs_certificate && kept.order.is_none() {
            kept.order = Some(Order::new(kept.name_key()?.public().hub(), &self.domain)?);
        }
        kept.registered_ms = Some((self.now_ms)());
        self.kept.write(&kept)?;
        let certificate_request = kept.order.as_ref().map(Order::request);
        match self.ask(&kept, Address::On { certificate_request })? {
            Answer::Done { certificate } => {
                if let Some(order) = kept.order.take() {
                    kept.certificate = Some(order.filled(certificate.ok_or(Failed::Unfit)?)?);
                    self.kept.write(&kept)?;
                    info!(name: "public_address.certified", "Got a certificate for the hub's public address");
                }
                Ok(DAILY)
            }
            Answer::NotYet { ask_again_s } => Ok(Duration::from_secs(ask_again_s).clamp(Duration::from_secs(1), DAILY)),
            Answer::Refused { why } => Err(Failed::Refused(why)),
        }
    }

    /// Asks for the hub's DNS records to be deleted, if it may have any. The name and the certificate stay, for when
    /// the address is turned on again. Returns how long to wait before calling this again, if it has to be.
    pub(crate) fn turn_off(&self) -> Result<Option<Duration>, Failed> {
        let Some(mut kept) = self.kept.read()? else { return Ok(None) };
        let Some(registered_ms) = kept.registered_ms else { return Ok(None) };
        let since = Duration::from_millis(u64::try_from((self.now_ms)() - registered_ms).unwrap_or(u64::MAX));
        match self.ask(&kept, Address::Off)? {
            Answer::Done { .. } => {
                // A request to turn it on that the hub stopped waiting for could still put the records back.
                if let Some(left) = ENDED_WITHIN.checked_sub(since).filter(|left| !left.is_zero()) {
                    return Ok(Some(left));
                }
                kept.registered_ms = None;
                self.kept.write(&kept)?;
                info!(name: "public_address.off", "Turned off the hub's public address");
                Ok(None)
            }
            Answer::NotYet { .. } => Err(Failed::Unfit),
            Answer::Refused { why } => Err(Failed::Refused(why)),
        }
    }

    /// Leaves the file as it is from now on, whatever the function answers.
    pub(crate) fn close(&self) {
        self.kept.close();
    }

    fn ask(&self, kept: &Kept, address: Address) -> Result<Answer, Failed> {
        let now_ms = u64::try_from((self.now_ms)()).unwrap_or_default();
        let request = SignedRequest::new(address, now_ms, &kept.name_key()?, &kept.iroh_key())?;
        let request = serde_json::to_string(&request).map_err(SigningFailed::Json)?;
        let (status, body) = self.fetcher.post_json(&self.function, &request, ANSWER_LIMIT)?;
        // A refusal has another status, and an answer like any other.
        serde_json::from_slice(&body).map_err(|_| Failed::Answered { status })
    }
}

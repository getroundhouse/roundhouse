//! What Roundhouse runs for a hub outside a person's infrastructure. The hub's switches say whether each is on.

use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::Rev;

#[rrpc::service]
pub trait RoundhouseLink {
    #[subscription]
    fn public_address() -> State<PublicAddressStatus, PublicAddressStatus>;

    /// Put right what the address lacks and check it now, rather than when the hub next would. How that goes appears in
    /// `public_address`.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn try_public_address() -> Command<()>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicAddressStatus {
    /// Orders what this hub process says. Never compare it to a stored record's revision.
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub standing: PublicAddressStanding,
    /// The hub is asking for what the address lacks, or checking it.
    #[n(3)]
    pub trying: bool,
    /// While it's turning on. `None` from a hub that doesn't say.
    #[n(4)]
    pub step: Option<TurningOnStep>,
}

/// What the hub is waiting for as its address turns on. The first time that's its certificate and then the check, since
/// DNS is ready before the certificate is. Turned on again, it's DNS and then the check, and a hub that starts with its
/// address on has only the check.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurningOnStep {
    #[n(1)]
    Certificate,
    /// New records take a few seconds to reach all of the domain's servers.
    #[n(2)]
    Dns,
    /// Its own request to the address.
    #[n(3)]
    Check,
    #[n(4)]
    Unknown,
}

/// It lasts only for this hub process, which checks the address again as it starts.
#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicAddressStanding {
    #[n(1)]
    Off,
    /// The hub has no certificate yet, or hasn't checked the address since it started.
    #[n(2)]
    TurningOn,
    /// The hub's request to its address got through.
    #[n(3)]
    On {
        #[n(1)]
        hostname: String,
    },
    /// The hub has a certificate, but its request to its address didn't get through.
    #[n(4)]
    Unreachable {
        #[n(1)]
        hostname: String,
    },
    #[n(5)]
    NoCertificate {
        #[n(1)]
        why: NoCertificate,
    },
    /// Roundhouse blocked the hub.
    #[n(6)]
    Blocked,
    #[n(7)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoCertificate {
    #[n(1)]
    NoAnswer,
    /// The hub's clock and Roundhouse's are too far apart.
    #[n(2)]
    Clock,
    /// Too many new hubs have asked from the same network today.
    #[n(3)]
    TooManyNewHubs,
    /// Let's Encrypt gives no more certificates for new hubs for now.
    #[n(4)]
    NoMoreCertificates,
    #[n(5)]
    Unknown,
}

impl PublicAddressStanding {
    /// `None` until the hub has a certificate for it.
    pub fn hostname(&self) -> Option<&str> {
        match self {
            Self::On { hostname } | Self::Unreachable { hostname } => Some(hostname),
            Self::Off | Self::TurningOn | Self::NoCertificate { .. } | Self::Blocked | Self::Unknown => None,
        }
    }
}

impl rrpc::Apply<Self> for PublicAddressStatus {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: Self, through: u64) -> rrpc::Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }
}

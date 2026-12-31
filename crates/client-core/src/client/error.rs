use protocol::client::startup::StartupFailure;
use protocol::client::{ApiError, ErrorCode};

use super::older_side::OlderSide;

/// Temporary, for as long as some calls are JSON. An rRPC call needs only its own outcome and [`rrpc::Error`], so
/// return those from calls that have left JSON, and add no variants here. Once every call has left it, only failures
/// to connect remain, and an error for dialing a hub replaces this (#3888).
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// A JSON call that times out or loses its connection gives this too.
    // Without `#[from]`, whose source would repeat the message in an error chain.
    #[error("{}", describe(*.0))]
    Rpc(rrpc::Error),
    #[error(transparent)]
    Api(#[from] ApiError),
    /// Dialing failed, or a JSON call's stream did while its connection stayed up.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("unexpected reply from the hub: {0}")]
    Unexpected(String),
    /// This device's key, which every hub knows it by, couldn't be had, such as where the system's credential store is
    /// locked or isn't running, so no hub can be dialed until a person fixes that.
    #[error("this device's key can't be had: {0}")]
    NoKey(String),
    /// The hub was reached as it started, and said why it couldn't. It has exited since.
    #[error("{}", didnt_start(.0))]
    DidntStart(StartupFailure),
}

impl From<rrpc::Error> for ClientError {
    fn from(error: rrpc::Error) -> Self {
        Self::Rpc(error)
    }
}

pub(crate) const NO_RESPONSE: &str = "the hub didn't respond";

fn describe(error: rrpc::Error) -> String {
    if matches!(error, rrpc::Error::Timeout | rrpc::Error::Disconnected) {
        NO_RESPONSE.to_string()
    } else {
        error.to_string()
    }
}

fn didnt_start(why: &StartupFailure) -> String {
    match why {
        StartupFailure::DiskFull => "the hub's disk is full. Free some space, then start the hub again".to_owned(),
        StartupFailure::TooOld { release } => {
            format!("the hub's data is from before {release}. Install {release}, run it once, then update again")
        }
        StartupFailure::TooNew => "a newer version has already updated the hub's data. Install that version".to_owned(),
        StartupFailure::Other(why) => format!("the hub couldn't start: {why}"),
        StartupFailure::Unknown => "the hub couldn't start".to_owned(),
    }
}

impl ClientError {
    /// Nothing came back from the hub. If a command was sent, it may still have taken effect.
    pub fn no_response(&self) -> bool {
        matches!(self, ClientError::Rpc(rrpc::Error::Timeout | rrpc::Error::Disconnected) | ClientError::Io(_))
    }

    /// Whether a connection that got this in place of what it waits for can't be used. Any other refusal is of that one
    /// thing.
    pub(crate) fn ends_startup(&self) -> bool {
        self.is_unauthorized() || self.no_response()
    }

    pub fn is_disconnected(&self) -> bool {
        matches!(self, ClientError::Rpc(rrpc::Error::Disconnected))
    }

    pub fn is_unsupported(&self) -> bool {
        matches!(self, ClientError::Rpc(rrpc::Error::Unsupported | rrpc::Error::Incompatible))
            || matches!(self, ClientError::Api(e) if e.code == ErrorCode::Unsupported)
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self, ClientError::Api(e) if e.code == ErrorCode::NotFound)
    }

    pub fn is_conflict(&self) -> bool {
        matches!(self, ClientError::Rpc(rrpc::Error::Conflict))
            || matches!(self, ClientError::Api(e) if e.code == ErrorCode::Conflict)
    }

    pub fn is_version_mismatch(&self) -> bool {
        matches!(self, ClientError::Api(e) if e.code == ErrorCode::VersionMismatch)
    }

    /// The hub refused our pairing code, or doesn't list our key.
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, ClientError::Rpc(rrpc::Error::Unauthorized))
            || matches!(self, ClientError::Api(e) if e.code == ErrorCode::Unauthorized)
    }

    /// Trying again can't fix it, so a person has to: the hub doesn't list this device's key, the device has no key to
    /// dial with, the hub said what someone has to do before it can start, or the hub is across a protocol break from
    /// this client, which is the older of the two. Anything else
    /// may be gone by the next try, such as a hub that can't be reached, a connection that went, or an older hub, which
    /// someone may update.
    pub fn needs_a_person(&self) -> bool {
        self.is_unauthorized()
            || matches!(self.older_side(), Some(OlderSide::Client { .. }))
            || matches!(
                self,
                ClientError::NoKey(_)
                    | ClientError::DidntStart(
                        StartupFailure::DiskFull | StartupFailure::TooOld { .. } | StartupFailure::TooNew
                    )
            )
    }

    /// Why the hub refused, when the only reason is that it would lose something, such as work that isn't pushed.
    /// Asking again with force does it anyway.
    pub fn would_lose(&self) -> Option<&str> {
        let ClientError::Api(e) = self else { return None };
        (e.code == ErrorCode::NeedsForce).then_some(e.message.as_str())
    }
}

pub type Result<T> = std::result::Result<T, ClientError>;

/// Nothing's there, or what was there went away as we connected: a hub that's exiting can accept a
/// connection and then drop it, and so can one that loses the race with another starting at once.
pub fn hub_is_missing(error: &ClientError) -> bool {
    match error {
        ClientError::Rpc(e) => *e == rrpc::Error::Disconnected,
        ClientError::Io(e) => matches!(
            e.kind(),
            std::io::ErrorKind::NotFound
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::BrokenPipe
        ),
        ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_) | ClientError::DidntStart(_) => false,
    }
}

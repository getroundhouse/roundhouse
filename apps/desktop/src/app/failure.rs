//! Why a hub connection failed, distinguishing local failures from remote network, key and authorization failures.

use client_core::{ClientError, OlderSide};
use local_hub::service::Manager;
use protocol::client::HubStatus;

/// Why the app isn't connected to a hub, as client-core's link holds it between tries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unconnected {
    Failed(ConnectionFailure),
    /// This machine's hub is running, and there's a real protocol break between it and this app.
    AcrossABreak(HubStatus),
    /// This machine's hub is stopped, and the app starts none in its place until someone starts it, as `StoppedHub`
    /// says whose it is.
    Stopped(StoppedHub),
}

/// Whose this machine's stopped hub is, which says what starts it, and whether the app looks again by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedHub {
    /// The app's own, which someone stopped from the app. The app starts it once they ask, and not before.
    Own,
    /// A service's, which `Manager` runs, and the app never starts a hub in place of. The app looks again by itself,
    /// so it connects once the service is started, however it's started.
    Service(Manager),
}

impl StoppedHub {
    /// Whether the app looks for it again by itself, rather than only once someone asks.
    pub(crate) fn is_tried_again(self) -> bool {
        match self {
            StoppedHub::Own => false,
            StoppedHub::Service(_) => true,
        }
    }

    /// Whether the app can start it, so Start is offered, in the window and the item alike: its own, and a service whose
    /// manager starts it for whoever asks.
    pub(crate) fn can_start(self) -> bool {
        match self {
            StoppedHub::Own => true,
            StoppedHub::Service(manager) => manager.starts_for_anyone(),
        }
    }

    /// How to start it when the app can't, which is from a terminal. `None` where Start starts it.
    pub(crate) fn started_by_hand(self) -> Option<String> {
        match self {
            StoppedHub::Service(manager) if !self.can_start() => {
                Some(format!("Start it from a terminal with \"{}\".", manager.start_command()))
            }
            StoppedHub::Own | StoppedHub::Service(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionFailure {
    /// This machine's hub couldn't be reached or started, which waits for Try again, or following its records failed,
    /// which is tried again by itself.
    Local(String),
    /// Remote hub couldn't be reached over the network; retried automatically.
    Unreachable { hosts: Vec<String> },
    /// Remote hub rejected our saved device token.
    Revoked,
    /// Remote hub answered with a different TLS key than the pinned one.
    KeyChanged { host: String },
    /// Remote hub shares no protocol version with this app, with which of the two is older. Retried automatically while
    /// the hub is.
    RemoteProtocolBreak(OlderSide),
    /// Any other failure talking to a remote hub, which is tried again by itself.
    RemoteOther(String),
}

impl ConnectionFailure {
    pub(super) fn of(local: bool, error: &ClientError) -> Self {
        if local {
            return Self::Local(error.to_string());
        }
        if let Some(older) = error.older_side() {
            return Self::RemoteProtocolBreak(older);
        }
        match error {
            ClientError::Unreachable { hosts, .. } => Self::Unreachable { hosts: hosts.clone() },
            ClientError::Io(_) | ClientError::Disconnected => Self::Unreachable { hosts: Vec::new() },
            ClientError::FingerprintMismatch { host } => Self::KeyChanged { host: host.clone() },
            ClientError::Api(_) if error.is_unauthorized() => Self::Revoked,
            ClientError::Api(api) => Self::RemoteOther(api.message.clone()),
            ClientError::Unexpected(detail) => Self::RemoteOther(detail.clone()),
        }
    }

    pub(super) fn of_follow(local: bool, message: String) -> Self {
        if local { Self::Local(message) } else { Self::RemoteOther(message) }
    }

    pub(crate) fn switcher_label(&self) -> &'static str {
        match self {
            Self::Local(_) | Self::Unreachable { .. } | Self::RemoteOther(_) => "Offline",
            Self::Revoked => "Access revoked",
            Self::KeyChanged { .. } => "Key changed",
            Self::RemoteProtocolBreak(_) => "Update required",
        }
    }

    pub(crate) fn needs_attention(&self) -> bool {
        matches!(self, Self::Revoked | Self::KeyChanged { .. } | Self::RemoteProtocolBreak(_))
    }
}

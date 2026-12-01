use client_core::{ClientError, OlderSide};
use local_hub::service::Manager;
use protocol::client::HubStatus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unconnected {
    Failed(ConnectionFailure),
    /// This machine's hub is running, and there's a real protocol break between it and this app.
    AcrossABreak(HubStatus),
    Stopped(StoppedHub),
}

/// Says what starts it, and whether the app looks again by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedHub {
    /// Someone stopped it from the app, which starts it once they ask, and not before.
    Own,
    /// The app never starts a hub in place of a service's, and looks again by itself, so it connects once the service
    /// is started, however it's started.
    Service(Manager),
}

impl StoppedHub {
    pub(crate) fn is_tried_again(self) -> bool {
        match self {
            StoppedHub::Own => false,
            StoppedHub::Service(_) => true,
        }
    }

    /// Its own, and a service whose manager starts it for whoever asks, so Start is offered.
    pub(crate) fn can_start(self) -> bool {
        match self {
            StoppedHub::Own => true,
            StoppedHub::Service(manager) => manager.starts_for_anyone(),
        }
    }

    /// From a terminal. `None` where Start starts it.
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
    /// Not reached or started, which waits for Try again, or following its records failed, which is tried again.
    Local(String),
    /// Tried again by itself.
    Unreachable { hosts: Vec<String> },
    /// Remote hub doesn't list this device's key, because it was revoked or never paired.
    Revoked,
    /// It answered with a different TLS key than the pinned one.
    KeyChanged { host: String },
    /// No protocol version in common, with which of the two is older. Tried again by itself while the hub is.
    RemoteProtocolBreak(OlderSide),
    /// This device's key couldn't be had, such as where the system's credential store refuses it. Waits for Try again.
    NoKey(String),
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
            ClientError::NoKey(detail) => Self::NoKey(detail.clone()),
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
            Self::NoKey(_) => "No key",
            Self::RemoteProtocolBreak(_) => "Update required",
        }
    }

    pub(crate) fn needs_attention(&self) -> bool {
        matches!(self, Self::Revoked | Self::KeyChanged { .. } | Self::NoKey(_) | Self::RemoteProtocolBreak(_))
    }
}

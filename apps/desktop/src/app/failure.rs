use client_core::{ClientError, OlderSide};
use local_hub::service::Manager;
use protocol::client::startup::StartupFailure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unconnected {
    Failed(ConnectionFailure),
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

    /// The app's hub, and a service whose manager starts it for whoever asks, so Start is offered.
    pub(crate) fn can_start(self) -> bool {
        match self {
            StoppedHub::Own => true,
            StoppedHub::Service(manager) => manager.starts_for_anyone(),
        }
    }

    /// Says how to start the hub from a terminal, or `None` where Start starts it.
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
    /// This computer's hub wasn't reached or started, which waits for Try again, or following its records failed, which
    /// is tried again.
    Local(String),
    /// Remote hub couldn't be reached over the network; retried automatically.
    Unreachable,
    /// Remote hub doesn't list this device's key, because it was revoked or never paired.
    Revoked,
    /// Remote hub shares no protocol version with this app, with which of the two is older. Retried automatically while
    /// the hub is.
    RemoteProtocolBreak(OlderSide),
    /// This device's key couldn't be had, such as where the system's credential store is locked or isn't running, so
    /// no hub, this computer's included, can be reached. Waits for Try again, which asks the store again.
    NoKey(String),
    /// The hub was reached as it started, and said why it couldn't.
    DidntStart(StartupFailure),
    /// Any other failure talking to a remote hub, which is tried again by itself.
    RemoteOther(String),
}

impl ConnectionFailure {
    pub(super) fn of(local: bool, error: &ClientError) -> Self {
        if let ClientError::DidntStart(why) = error {
            return Self::DidntStart(why.clone());
        }
        // Without this device's key no hub can be reached, this computer's included, so that's said the same of either.
        if local && !matches!(error, ClientError::NoKey(_)) {
            return Self::Local(error.to_string());
        }
        if let Some(older) = error.older_side() {
            return Self::RemoteProtocolBreak(older);
        }
        match error {
            _ if error.no_response() => Self::Unreachable,
            _ if error.is_unauthorized() => Self::Revoked,
            ClientError::NoKey(detail) => Self::NoKey(detail.clone()),
            ClientError::Unexpected(detail) => Self::RemoteOther(detail.clone()),
            ClientError::Rpc(_) | ClientError::Api(_) | ClientError::Io(_) | ClientError::DidntStart(_) => {
                Self::RemoteOther(error.to_string())
            }
        }
    }

    pub(super) fn of_follow(local: bool, message: String) -> Self {
        if local { Self::Local(message) } else { Self::RemoteOther(message) }
    }

    pub(crate) fn switcher_label(&self) -> &'static str {
        match self {
            Self::Local(_) | Self::Unreachable | Self::DidntStart(_) | Self::RemoteOther(_) => "Offline",
            Self::Revoked => "Access revoked",
            Self::NoKey(_) => "No key",
            Self::RemoteProtocolBreak(_) => "Update required",
        }
    }

    pub(crate) fn needs_attention(&self) -> bool {
        matches!(self, Self::Revoked | Self::NoKey(_) | Self::RemoteProtocolBreak(_) | Self::DidntStart(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without this device's key no hub can be dialed, so that's said of this computer's hub as of a paired one, and
    /// with Try again, which asks the store again.
    #[test]
    fn no_key_is_said_of_this_computers_hub_as_of_a_paired_one() {
        let no_key = ClientError::NoKey("the Keychain is locked".into());
        let unreachable = ClientError::Io(std::io::ErrorKind::ConnectionRefused.into());

        for local in [true, false] {
            assert_eq!(
                ConnectionFailure::of(local, &no_key),
                ConnectionFailure::NoKey("the Keychain is locked".into())
            );
        }
        assert!(matches!(ConnectionFailure::of(true, &unreachable), ConnectionFailure::Local(_)));
        assert_eq!(ConnectionFailure::of(false, &unreachable), ConnectionFailure::Unreachable);
    }
}

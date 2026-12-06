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
            ClientError::Io(_) | ClientError::Disconnected => Self::Unreachable,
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
            Self::Local(_) | Self::Unreachable | Self::RemoteOther(_) => "Offline",
            Self::Revoked => "Access revoked",
            Self::NoKey(_) => "No key",
            Self::RemoteProtocolBreak(_) => "Update required",
        }
    }

    pub(crate) fn needs_attention(&self) -> bool {
        matches!(self, Self::Revoked | Self::NoKey(_) | Self::RemoteProtocolBreak(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[spec_link::spec("updates/updating-a-hub.md", "updating-the-hub-doesn-t-wait-for-its-devices")]
    #[test]
    fn a_paired_hub_across_a_protocol_break_says_an_update_is_required_whichever_side_is_older() {
        let app_older = ConnectionFailure::RemoteProtocolBreak(OlderSide::Client { hub_version: "0.1.9".to_string() });
        let hub_older = ConnectionFailure::RemoteProtocolBreak(OlderSide::Hub { version: None });

        assert_eq!(app_older.switcher_label(), "Update required");
        assert_eq!(hub_older.switcher_label(), "Update required");
        assert_eq!(ConnectionFailure::Unreachable.switcher_label(), "Offline");
    }

    /// systemd starts a service only for an administrator, so the strip, the main pane, the hub switcher and the item
    /// offer no Start for one, and say the command that starts it.
    #[spec_link::spec(
        "updates/no-hub.md",
        "a-stopped-hub-leaves-the-workspace-on-screen-and-the-strip-along-the-window-s-top-says-the-hub-is-stopped"
    )]
    #[spec_link::spec("updates/no-hub.md", "start-starts-the-hub-and-the-app-connects-once-the-hub-is-listening")]
    #[test]
    fn the_app_starts_its_own_hub_and_a_service_launchd_runs_but_not_one_systemd_runs() {
        let (own, launchd, systemd) =
            (StoppedHub::Own, StoppedHub::Service(Manager::Launchd), StoppedHub::Service(Manager::Systemd));

        assert!(own.can_start() && own.started_by_hand().is_none());
        assert!(launchd.can_start() && launchd.started_by_hand().is_none());
        assert!(!systemd.can_start());
        assert_eq!(
            systemd.started_by_hand().as_deref(),
            Some("Start it from a terminal with \"sudo systemctl start roundhouse-hub.service\".")
        );
    }
}

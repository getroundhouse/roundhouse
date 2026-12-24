//! A service hub's latest feed check and its current or last failed update.

use std::time::Duration;

use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::Rev;

/// Allow for the feed, its signature and worker records on a slow connection.
pub const CHECK_TIMEOUT: Duration = Duration::from_mins(2);

#[rrpc::service]
pub trait HubUpdates {
    #[subscription]
    fn current() -> State<UpdateStatus, UpdateStatus>;

    /// Join the running attempt or start the latest eligible release on this hub's channel.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn update() -> Command<UpdateOutcome>;

    /// Join a running download or check the feed before choosing a release.
    #[rpc(timeout = CHECK_TIMEOUT)]
    fn check_and_update() -> Command<UpdateOutcome>;

    /// Read the update feed without requesting installation. The result, including failure, appears in `current`.
    #[rpc(timeout = CHECK_TIMEOUT)]
    fn check() -> Command<UpdateResult>;

    /// Save the choice and request a fresh check. An admitted update keeps its target.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn set_channel(channel: Channel) -> Command<UpdateResult>;
}

pub type UpdateResult = Result<(), UpdateRefusal>;

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateRefusal {
    #[n(1)]
    #[error("This hub doesn’t manage its own updates.")]
    NotManaged,
    #[n(2)]
    #[error("This hub doesn’t recognize that release channel.")]
    UnknownChannel,
}

#[rrpc::message(open)]
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[n(1)]
    Edge,
    #[n(2)]
    Stable,
    /// A newer peer's choice. Keep its status readable without selecting a channel on its behalf.
    #[n(3)]
    #[serde(other)]
    Unknown,
}

/// Admission says nothing about placement or restart.
#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    #[n(1)]
    Updating {
        #[n(1)]
        to: String,
    },
    #[n(2)]
    Current,
    #[n(3)]
    Unavailable {
        #[n(1)]
        reason: String,
    },
}

/// Both the check and the attempt last only for this hub process.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatus {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub check: Check,
    /// An update keeps its target even when the next check offers a different release.
    #[n(3)]
    pub attempt: Option<UpdateAttempt>,
    /// Only hubs that offer both `set_channel` and `check` report a channel.
    #[n(4)]
    pub channel: Option<Channel>,
    /// Whether the running version exceeded every release at the last successful check on this channel.
    #[n(5)]
    pub ahead: Option<bool>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    #[n(1)]
    NotManaged,
    #[n(2)]
    NotChecked,
    #[n(3)]
    Checked(#[n(1)] Reading),
    #[n(4)]
    Failed {
        #[n(1)]
        at_ms: i64,
        #[n(2)]
        reason: String,
        #[n(3)]
        previous: Option<Reading>,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    #[n(1)]
    pub at_ms: i64,
    /// None when the check found no eligible update.
    #[n(2)]
    pub version: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateAttempt {
    /// Downloading, checking and placing `to`, after which the hub restarts on it.
    #[n(1)]
    UnderWay {
        #[n(1)]
        to: String,
    },
    /// It left the hub as it was, to try again.
    #[n(2)]
    Failed {
        #[n(1)]
        to: String,
        #[n(2)]
        why: String,
    },
    /// A client shows it as none.
    #[n(3)]
    Unknown,
}

impl Check {
    pub fn last_reading(&self) -> Option<&Reading> {
        match self {
            Self::NotManaged | Self::NotChecked => None,
            Self::Checked(reading) => Some(reading),
            Self::Failed { previous, .. } => previous.as_ref(),
        }
    }

    /// For display. The hub chooses the release when it accepts the request.
    pub fn offered(&self) -> Option<&str> {
        self.last_reading()?.version.as_deref()
    }
}

impl rrpc::Apply<Self> for UpdateStatus {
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

#[cfg(test)]
#[test]
fn clients_and_hubs_can_still_share_update_status_when_only_one_knows_channels() {
    #[rrpc::message]
    #[derive(Debug, PartialEq, Eq)]
    struct Earlier {
        #[n(1)]
        through: Rev,
        #[n(2)]
        check: Check,
        #[n(3)]
        attempt: Option<UpdateAttempt>,
    }
    let old =
        Earlier { through: Rev::new(3), check: Check::Checked(Reading { at_ms: 2, version: None }), attempt: None };

    let mut new: UpdateStatus = rrpc::decode(&rrpc::encode(&old).unwrap()).unwrap();
    assert_eq!((new.channel, new.ahead), (None, None));

    new.channel = Some(Channel::Stable);
    new.ahead = Some(true);
    assert_eq!(rrpc::decode::<Earlier>(&rrpc::encode(new).unwrap()).unwrap(), old);
}

#[cfg(test)]
#[test]
fn a_new_channel_keeps_the_status_and_saved_settings_readable() {
    #[rrpc::message]
    enum Later {
        #[n(42)]
        Beta,
    }
    let bytes = rrpc::encode(Some(Later::Beta)).unwrap();
    assert_eq!(rrpc::decode::<Option<Channel>>(&bytes).unwrap(), Some(Channel::Unknown));
    assert_eq!(serde_json::from_str::<Channel>(r#""beta""#).unwrap(), Channel::Unknown);
}

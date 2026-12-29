//! What the system a hub runs on lets the hub's agents do.

use serde::{Deserialize, Serialize};

use crate::model::Rev;

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastSystemPermissions {
    /// Orders what this hub process has found. Never compare it to a stored record's revision.
    #[n(1)]
    pub through: Rev,
    /// `None` on a system the hub has nothing to say of, and for a hub run by hand on a Mac, which macOS counts as
    /// part of the terminal it was run from. Each permission is unknown until the hub's first check.
    #[n(2)]
    pub permissions: Option<SystemPermissions>,
}

impl rrpc::Apply<Self> for LastSystemPermissions {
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

/// A variant for each system, since no two let a person allow the same things.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemPermissions {
    #[n(1)]
    MacOs(#[n(1)] MacOsPermissions),
    /// A system from after this client.
    #[n(2)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacOsPermissions {
    #[n(1)]
    pub started: MacOsHubStart,
    #[n(2)]
    pub full_disk_access: MacOsPermission,
    #[n(3)]
    pub screen_recording: MacOsPermission,
    /// macOS's Accessibility.
    #[n(4)]
    pub control_other_apps: MacOsPermission,
}

/// Decides which app macOS holds each permission for.
#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacOsHubStart {
    /// By the app through its launcher. macOS holds Full Disk Access and Screen Recording for the app, and the rest for
    /// the launcher.
    #[n(1)]
    Launcher,
    /// By the app itself, as when its launcher is off in Login Items. macOS holds everything for the app.
    #[n(2)]
    App,
    /// Through the launcher installed with the service, which macOS holds everything for.
    #[n(3)]
    Service,
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MacOsPermission {
    #[n(1)]
    Allowed,
    /// Refused or never asked about. macOS doesn't say which.
    #[n(2)]
    Off,
    /// The hub couldn't check.
    #[n(3)]
    #[serde(other)]
    Unknown,
}

use std::io::{self, Write};

use protocol::client::system_permissions::MacOsPermission;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use super::mac as system;
#[cfg(not(target_os = "macos"))]
use super::none as system;

/// The worker program's role that prints them. macOS counts it as part of whatever it holds the hub's permissions for.
pub const CHECKS_PERMISSIONS: &str = "check-permissions";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standings {
    pub full_disk_access: MacOsPermission,
    pub screen_recording: MacOsPermission,
    pub control_other_apps: MacOsPermission,
}

impl Standings {
    pub const UNKNOWN: Self = Self {
        full_disk_access: MacOsPermission::Unknown,
        screen_recording: MacOsPermission::Unknown,
        control_other_apps: MacOsPermission::Unknown,
    };

    /// For this process, without asking the person for any.
    pub fn check() -> Self {
        Self {
            full_disk_access: system::full_disk_access(),
            screen_recording: system::screen_recording(),
            control_other_apps: system::control_other_apps(),
        }
    }

    pub fn print(&self, out: &mut impl Write) -> io::Result<()> {
        serde_json::to_writer(&mut *out, self)?;
        out.flush()
    }

    pub fn printed(said: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_printed_reads_back_with_each_permission_in_its_place() {
        let standings = Standings {
            full_disk_access: MacOsPermission::Allowed,
            screen_recording: MacOsPermission::Off,
            control_other_apps: MacOsPermission::Unknown,
        };
        let mut printed = Vec::new();
        standings.print(&mut printed).unwrap();

        assert_eq!(Standings::printed(&printed).unwrap(), standings);
    }

    #[test]
    fn a_check_answers_for_each_on_a_mac_and_for_none_elsewhere() {
        let Standings { full_disk_access, screen_recording, control_other_apps } = Standings::check();

        for standing in [full_disk_access, screen_recording, control_other_apps] {
            assert_eq!(standing == MacOsPermission::Unknown, !cfg!(target_os = "macos"));
        }
    }
}

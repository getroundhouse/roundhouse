//! Which service manager runs a hub installed as a service, and what each says to start it.

use std::path::Path;

use super::{launchd, systemd};

/// The service manager that runs a hub installed as a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Launchd,
    Systemd,
}

impl Manager {
    /// This machine's: launchd on a Mac and systemd on Linux. Windows registers no hub as a service, so it has none.
    pub const THIS: Option<Manager> = if cfg!(target_os = "macos") {
        Some(Manager::Launchd)
    } else if cfg!(target_os = "linux") {
        Some(Manager::Systemd)
    } else {
        None
    };

    /// Where it keeps the hub's definition, which `roundhouse hub install` writes.
    pub fn definition(self) -> &'static Path {
        Path::new(match self {
            Manager::Launchd => launchd::PLIST,
            Manager::Systemd => systemd::UNIT_FILE,
        })
    }

    /// Whether whoever uses this machine can start its stopped service, so the app offers to. launchd starts a launch
    /// daemon that's loaded for anyone who asks, as `docs/reference/launchd.md` says. systemd asks polkit, which
    /// nothing here has been tried with.
    pub fn starts_for_anyone(self) -> bool {
        match self {
            Manager::Launchd => true,
            Manager::Systemd => false,
        }
    }

    /// The command that starts its stopped service from a terminal.
    pub fn start_command(self) -> String {
        match self {
            Manager::Launchd => format!("launchctl kickstart {}", launchd::TARGET),
            Manager::Systemd => format!("sudo systemctl start {}", systemd::UNIT),
        }
    }
}

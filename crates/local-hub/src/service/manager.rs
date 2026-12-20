use std::path::Path;

use super::{launchd, systemd};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Launchd,
    Systemd,
}

impl Manager {
    /// `None` on Windows, which registers no hub as a service.
    pub const THIS: Option<Manager> = if cfg!(target_os = "macos") {
        Some(Manager::Launchd)
    } else if cfg!(target_os = "linux") {
        Some(Manager::Systemd)
    } else {
        None
    };

    pub fn definition(self) -> &'static Path {
        Path::new(match self {
            Manager::Launchd => launchd::PLIST,
            Manager::Systemd => systemd::UNIT_FILE,
        })
    }

    /// launchd starts a loaded launch daemon for anyone who asks, as `docs/reference/launchd.md` says. systemd asks
    /// polkit, which nothing here has been tried with.
    pub fn starts_for_anyone(self) -> bool {
        match self {
            Manager::Launchd => true,
            Manager::Systemd => false,
        }
    }

    pub fn start_command(self) -> String {
        match self {
            Manager::Launchd => format!("launchctl kickstart {}", launchd::TARGET),
            Manager::Systemd => format!("sudo systemctl start {}", systemd::UNIT),
        }
    }
}

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use mac_permissions::{CHECKS_PERMISSIONS, Standings};
use protocol::client::machines::{MacHubStart, MacPermissions};
use tokio::process::Command;
use tracing::warn;

/// Within the call's own three seconds, so a check that hangs still gets the app an answer.
const CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// How a Mac's hub finds what macOS lets its agents do.
pub(crate) struct PermissionCheck {
    pub(crate) started: MacHubStart,
    /// The worker program, which macOS holds the same permissions for as the agents a worker starts.
    pub(crate) checker: PathBuf,
}

#[derive(Debug, thiserror::Error)]
enum Unchecked {
    #[error("the check couldn't be started: {0}")]
    Unstarted(std::io::Error),
    #[error("the check didn't answer within {CHECK_TIMEOUT:?}")]
    TimedOut,
    #[error("the check's answer couldn't be read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

impl PermissionCheck {
    pub(crate) async fn read(&self) -> MacPermissions {
        let standings = self.standings().await.unwrap_or_else(|error| {
            warn!(name: "permissions.unchecked", %error, "Couldn't check what macOS lets agents do");
            Standings::UNKNOWN
        });
        let Standings { full_disk_access, screen_recording, control_other_apps } = standings;
        MacPermissions { started: self.started, full_disk_access, screen_recording, control_other_apps }
    }

    async fn standings(&self) -> Result<Standings, Unchecked> {
        let mut command = Command::new(&self.checker);
        command.arg(CHECKS_PERMISSIONS).stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        let output = tokio::time::timeout(CHECK_TIMEOUT, command.output()).await.map_err(|_| Unchecked::TimedOut)?;
        Ok(Standings::printed(&output.map_err(Unchecked::Unstarted)?.stdout)?)
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::machines::MacPermission;

    use super::*;

    #[tokio::test]
    async fn a_check_that_gives_no_answer_leaves_each_permission_unknown() {
        let says_nothing = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");
        for checker in [says_nothing, "/no/such/program"] {
            let check = PermissionCheck { started: MacHubStart::Service, checker: checker.into() };

            let MacPermissions { started, full_disk_access, screen_recording, control_other_apps } = check.read().await;

            assert_eq!(started, MacHubStart::Service, "the app still knows which app to name");
            assert_eq!([full_disk_access, screen_recording, control_other_apps], [MacPermission::Unknown; 3]);
        }
    }
}

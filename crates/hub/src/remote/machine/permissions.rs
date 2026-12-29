use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use macos_permissions::{CHECKS_PERMISSIONS, Standings};
use parking_lot::Mutex;
use protocol::client::system_permissions::{LastSystemPermissions, MacOsHubStart, MacOsPermissions, SystemPermissions};
use protocol::model::Rev;
use tokio::process::Command;
use tokio::sync::watch;
use tracing::warn;

/// Within the call's own three seconds, so a check that hangs still gets the app an answer.
const CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// What the hub's system lets its agents do, as of the last check.
pub(crate) struct AgentsSystemPermissions {
    /// Only a Mac has one. `None` elsewhere, and for a hub that macOS counts as part of something else.
    check: Option<PermissionCheck>,
    last: Mutex<LastSystemPermissions>,
    changed: watch::Sender<()>,
}

impl AgentsSystemPermissions {
    pub(crate) fn new(check: Option<PermissionCheck>) -> Self {
        let permissions = check.as_ref().map(|check| SystemPermissions::MacOs(check.found(Standings::UNKNOWN)));
        let last = Mutex::new(LastSystemPermissions { through: Rev::new(1), permissions });
        Self { check, last, changed: watch::Sender::new(()) }
    }

    pub(crate) fn last(&self) -> LastSystemPermissions {
        *self.last.lock()
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Two at once can end out of order. The page asks again every few seconds, which puts that right.
    pub(crate) async fn refresh(&self) -> Option<SystemPermissions> {
        let permissions = SystemPermissions::MacOs(self.check.as_ref()?.read().await);
        self.say(Some(permissions));
        Some(permissions)
    }

    pub(crate) fn say(&self, permissions: Option<SystemPermissions>) {
        {
            let mut last = self.last.lock();
            if last.permissions == permissions {
                return;
            }
            *last = LastSystemPermissions { through: Rev::new(last.through.get() + 1), permissions };
        }
        self.changed.send_replace(());
    }
}

/// How a Mac's hub finds what macOS lets its agents do.
pub(crate) struct PermissionCheck {
    pub(crate) started: MacOsHubStart,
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
    async fn read(&self) -> MacOsPermissions {
        self.found(self.standings().await.unwrap_or_else(|error| {
            warn!(name: "permissions.unchecked", %error, "Couldn't check what macOS lets agents do");
            Standings::UNKNOWN
        }))
    }

    fn found(&self, standings: Standings) -> MacOsPermissions {
        let Standings { full_disk_access, screen_recording, control_other_apps } = standings;
        MacOsPermissions { started: self.started, full_disk_access, screen_recording, control_other_apps }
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
    use protocol::client::system_permissions::MacOsPermission;

    use super::*;

    #[tokio::test]
    async fn a_check_that_gives_no_answer_leaves_each_permission_unknown() {
        let says_nothing = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");
        for checker in [says_nothing, "/no/such/program"] {
            let check = PermissionCheck { started: MacOsHubStart::Service, checker: checker.into() };

            let permissions = AgentsSystemPermissions::new(Some(check));
            let unchecked = permissions.last();

            let found = permissions.refresh().await;

            let Some(SystemPermissions::MacOs(found)) = found else { panic!("a Mac's: {found:?}") };
            let MacOsPermissions { started, full_disk_access, screen_recording, control_other_apps } = found;
            assert_eq!(started, MacOsHubStart::Service, "the app still knows which app to name");
            assert_eq!([full_disk_access, screen_recording, control_other_apps], [MacOsPermission::Unknown; 3]);
            assert_eq!(unchecked, permissions.last(), "it stood as unknown before the check too");
        }
    }
}

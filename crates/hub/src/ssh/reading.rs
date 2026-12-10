use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::model::SshLogin;
use tokio::process::Command;

use crate::machine_environment::MachineEnvironment;

/// How long the hub lets `ssh` take, connecting and all, before it stops it, so one that hangs holds up only the read.
const READ_WITHIN: Duration = Duration::from_secs(15);

/// GitHub answers by naming whose key it took. `BatchMode`, so an unknown host key or a key with a passphrase fails
/// rather than waiting on a prompt nobody sees, and nothing is added to `known_hosts`.
const ASKED: [&str; 7] = ["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "--", "git@github.com"];

enum Backing {
    System(MachineEnvironment),
    #[cfg_attr(not(any(test, feature = "testing")), expect(dead_code, reason = "constructed only in tests"))]
    StandIn(Arc<Mutex<SshLogin>>),
}

pub(crate) struct Ssh {
    backing: Backing,
}

impl Ssh {
    pub(crate) fn new(machine: MachineEnvironment) -> Self {
        Self { backing: Backing::System(machine) }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn stand_in(login: SshLogin) -> Self {
        Self { backing: Backing::StandIn(Arc::new(Mutex::new(login))) }
    }

    /// [`SshLogin::CouldntTell`] when there's no `ssh`, it took longer than [`READ_WITHIN`], or it printed anything
    /// else, as when github.com's host key isn't one it knows.
    pub(crate) async fn read(&self) -> SshLogin {
        match &self.backing {
            Backing::System(machine) => {
                let mut command = Command::new("ssh");
                command.args(ASKED).stdin(Stdio::null()).kill_on_drop(true);
                machine.given().apply(command.as_std_mut());
                match tokio::time::timeout(READ_WITHIN, command.output()).await {
                    Ok(Ok(output)) => said(&String::from_utf8_lossy(&output.stderr)),
                    Ok(Err(_)) | Err(_) => SshLogin::CouldntTell,
                }
            }
            Backing::StandIn(login) => login.lock().clone(),
        }
    }
}

/// `Hi ada! You've successfully authenticated, …` for a key it takes as `ada`'s, and `… Permission denied
/// (publickey).` for none. A deploy key's greeting names a repository rather than a user, so it's no user's.
pub(super) fn said(stderr: &str) -> SshLogin {
    for line in stderr.lines() {
        if let Some((username, _)) = line.strip_prefix("Hi ").and_then(|rest| rest.split_once('!'))
            && is_username(username)
        {
            return SshLogin::Key { username: username.into() };
        }
    }
    if stderr.contains("Permission denied (publickey)") { SshLogin::NoKey } else { SshLogin::CouldntTell }
}

/// Whether `name` could be a GitHub username: letters, digits and hyphens, as GitHub allows.
fn is_username(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

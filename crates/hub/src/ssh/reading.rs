use std::process::Stdio;
use std::time::Duration;

use protocol::model::SshLogin;
use tokio::process::Command;

use crate::machine_environment::MachineEnvironment;

/// How long the hub lets `ssh` take, connecting and all, before it stops it, so one that hangs holds up only the read.
const READ_WITHIN: Duration = Duration::from_secs(15);

/// GitHub answers by naming whose key it took. `BatchMode`, so an unknown host key or a key with a passphrase fails
/// rather than waiting on a prompt nobody sees, and nothing is added to `known_hosts`.
const ASKED: [&str; 7] = ["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "--", "git@github.com"];

pub(crate) struct Ssh {
    machine: MachineEnvironment,
}

impl Ssh {
    pub(crate) fn new(machine: MachineEnvironment) -> Self {
        Self { machine }
    }

    /// [`SshLogin::CouldntTell`] when there's no `ssh`, it took longer than [`READ_WITHIN`], or it printed anything
    /// else, as when github.com's host key isn't one it knows.
    pub(crate) async fn read(&self) -> SshLogin {
        let mut command = Command::new("ssh");
        command.args(ASKED).stdin(Stdio::null()).kill_on_drop(true);
        self.machine.given().apply(command.as_std_mut());
        match tokio::time::timeout(READ_WITHIN, command.output()).await {
            Ok(Ok(output)) => said(&String::from_utf8_lossy(&output.stderr)),
            Ok(Err(_)) | Err(_) => SshLogin::CouldntTell,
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

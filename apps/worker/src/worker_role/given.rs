use std::path::PathBuf;

use anyhow::Context;

use crate::Config;

pub(crate) struct Given {
    pub workspaces_root: PathBuf,
    pub state_dir: PathBuf,
    pub clones_dir: PathBuf,
    pub clis: agents_managed::AgentClis,
    pub config: Config,
    pub metrics: Option<std::sync::Arc<worker::Metrics>>,
}

impl Given {
    pub(super) fn config(self) -> anyhow::Result<worker::Config> {
        let exe = std::env::current_exe().context(
            "finding this binary, which deletes worktrees, answers git, and starts shells and chats' helpers",
        )?;
        Ok(worker::Config {
            build: self.config.build,
            metrics: self.metrics,
            workspaces_root: self.workspaces_root,
            state_dir: self.state_dir,
            clones_dir: self.clones_dir,
            home: std::env::var_os(protocol::paths::HOME_VAR).map(PathBuf::from),
            clis: self.clis,
            scratch_dir: std::env::temp_dir(),
            deleter: worker::Deleter(process::Program::new(&exe, ["delete", "--"])),
            credential_helper: worker::CredentialHelper(process::Program::new(&exe, ["git-credential", "--"])),
            aws_credential_helper: worker::AwsCredentialHelper(process::Program::new(&exe, ["aws-credential", "--"])),
            computer_helper: worker::ComputerHelper(
                self.config.computer_helper.unwrap_or_else(|| process::Program::new(&exe, [computer::HELPER_MODE])),
            ),
            pty_starter: exe,
            // This process's own environment, as the provider started it.
            machine: process::Environment::NONE,
            timers: self.config.worker_timers,
        })
    }
}

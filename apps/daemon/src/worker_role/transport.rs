use super::attaching;
use crate::Config;
use crate::runtime::run_to_end;
use anyhow::Context;
use std::path::PathBuf;

pub(crate) enum Transport {
    Stdio,
    Attach,
    Dial(super::Dial),
}

pub(crate) struct Given {
    pub workspaces_root: PathBuf,
    pub state_dir: PathBuf,
    pub clones_dir: PathBuf,
    pub provider: Option<String>,
    pub claude_bin: Option<PathBuf>,
    pub codex_bin: Option<PathBuf>,
    pub antigravity_bin: Option<PathBuf>,
    pub config: Config,
}

pub(crate) fn run(transport: Transport, given: Given) -> anyhow::Result<()> {
    match transport {
        Transport::Stdio => on_stdio(given),
        Transport::Attach => attaching::attach(&given),
        Transport::Dial(how) => super::dialing::dial(given, how),
    }
}

fn on_stdio(given: Given) -> anyhow::Result<()> {
    // Held until this process exits, since a provider's `connect` can be asked more than once.
    let (_claim, refused) = match worker::claim_instance(&given.state_dir) {
        Ok(claim) => (Some(claim), None),
        Err(e @ worker::ClaimError::Taken(_)) => (None, Some(e.to_string())),
        Err(e) => return Err(e.into()),
    };
    let config = config(given, refused)?;
    run_to_end(worker::serve(tokio::io::stdin(), tokio::io::stdout(), config))?;
    Ok(())
}

pub(super) fn config(given: Given, refused: Option<String>) -> anyhow::Result<worker::Config> {
    let exe = std::env::current_exe().context("finding this binary to delete worktrees with, and answer git with")?;
    Ok(worker::Config {
        build: given.config.build,
        workspaces_root: given.workspaces_root,
        state_dir: given.state_dir,
        clones_dir: given.clones_dir,
        home: std::env::var_os(protocol::paths::HOME_VAR).map(PathBuf::from),
        path: std::env::var_os("PATH"),
        claude_bin: given.claude_bin,
        codex_bin: given.codex_bin,
        antigravity_bin: given.antigravity_bin,
        scratch_dir: std::env::temp_dir(),
        deleter: worker::Deleter::new(&exe, ["delete", "--"]),
        credential_helper: worker::CredentialHelper::new(exe, ["git-credential", "--"]),
        // This process's own environment, as the provider started it.
        machine: process::Environment::NONE,
        provider: given.provider.map(worker::setup::ProviderKind::new),
        refused,
        timers: given.config.worker_timers,
    })
}

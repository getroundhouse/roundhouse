use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use protocol::client::HubStart;

use crate::worker_reach::WorkerReach;
use crate::{Config, hub_role, preflight, service_log, worker_role};

#[derive(Parser)]
#[command(name = protocol::paths::DAEMON_NAME, about = "Runs as a hub or a worker")]
#[command(after_help = include_str!("../../../tools/package/minicbor.txt"))]
// Standalone hub archives carry just the two programs. Keep the full notices in the daemon's long help.
#[command(after_long_help = concat!(
    include_str!("../../../tools/package/minicbor.txt"),
    "\n",
    include_str!("../../../tools/package/zstd.txt")
))]
struct Args {
    #[command(subcommand)]
    role: Role,
}

#[derive(Subcommand)]
enum Role {
    /// Owns state and serves the clients that dial it.
    Hub {
        /// Say that a client started this because it needed one, so a client may restart it.
        #[arg(long, conflicts_with = "service")]
        on_demand: bool,
        /// Say that the machine's service manager started this, as `roundhouse hub install` has it do.
        #[arg(long)]
        service: bool,
    },
    /// Deletes the worktrees a worker moved aside when archiving, in a separate process so it can outlive the
    /// worker.
    #[command(hide = true)]
    Delete {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Called by a Codex process that the worker started with a hub login.
    #[command(hide = true)]
    CodexCredential,
    /// Answers git as its credential helper for github.com, with what the worker whose files are in `dir` was given.
    #[command(hide = true)]
    GitCredential {
        dir: PathBuf,
        /// What git asks: `get`, `store` or `erase`.
        action: String,
    },
    /// Prints this build's two floors, as `update_feed::Floors` has them, for the release workflow to write in the
    /// update feed. It's named for the first floor, the worker protocol's versions, until #2275 renames it.
    #[command(hide = true)]
    WorkerVersions,
    /// Run by the login shell a hub asks for the environment the profile gives, so reading it needs none of the
    /// machine's programs, such as its `env`.
    #[command(hide = true, name = process::PRINTS_ENVIRONMENT)]
    PrintEnvironment,
    /// Run by a worker to start a terminal's shell on its PTY, and by a client to start a hub, or by `worker --detach`
    /// to start the worker, apart from itself, so none of them forks. It leads a new session, then runs the program in
    /// its place.
    #[command(hide = true, name = process::STARTS_IN_A_SESSION)]
    StartInSession {
        /// What to start, and where, as `process::Detached` and `process::OnPty` write it.
        #[arg(raw = true)]
        asked: Vec<OsString>,
    },
    #[command(hide = true)]
    Preflight {
        #[arg(value_parser = preflight::parse_agent)]
        agent: protocol::model::AgentKind,
        checkout: PathBuf,
    },
    /// Ends the worker whose state directory is `state_dir`, and what it left there, giving them a few seconds to stop
    /// by themselves, or none with `--now`. Run by a provider's program on the worker's machine.
    #[command(hide = true)]
    EndWorker {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        now: bool,
    },
    /// Uses apps for one chat, as its worker asks on stdin, answering each on stdout. Started by the worker the first
    /// time the chat uses an app.
    #[command(hide = true, name = computer::HELPER_MODE)]
    ComputerHelper,
    /// Runs agents and git for a workspace. Started by a hub's provider.
    #[command(group(clap::ArgGroup::new("transport").required(true)))]
    Worker {
        #[command(flatten)]
        reach: WorkerReach,
        /// Where the worker writes its log, in place of stderr, added to the end.
        #[arg(long)]
        log: Option<PathBuf>,
        /// Start the worker apart from whatever ran this, and return once it has started, so it outlives it, such as a
        /// hub that restarts, or a command run in a VM, whose session ends with it. It logs to `--log`, which takes
        /// its stderr too.
        #[arg(long, requires_all = ["ticket", "log"])]
        detach: bool,
        /// Where worktrees go.
        #[arg(long)]
        workspaces_root: PathBuf,
        /// The worker's state directory, where it records what it runs, so it can be stopped if this process is
        /// killed, and keeps the setup log and each run's files.
        #[arg(long)]
        state_dir: PathBuf,
        /// Where the worker keeps its clones of the repositories it's told of by their address, which every worker its
        /// provider runs on this machine shares.
        #[arg(long)]
        clones_dir: PathBuf,
    },
}

/// A workspace's code can be another build of Roundhouse, which these would point at this hub. Git hooks run it too,
/// so this covers every command rather than a few.
fn forget_hub_variables(also: &[&str]) {
    forget(&protocol::paths::HUB_ONLY_ENV);
    forget(also);
}

/// A hub started from inside a Claude session, such as by an agent, passes it on to everything the daemon starts, and a
/// Claude CLI among them, however far down, would take itself for part of that session.
fn forget_a_parent_claude_session() {
    forget(agents::claude::PARENT_SESSION_ENV);
}

fn forget(names: &[&str]) {
    for name in names {
        // SAFETY: `run`, which is all a `main` does, calls this on the main thread before any other exists, so nothing
        // can be reading the environment.
        unsafe { std::env::remove_var(name) };
    }
}

fn say_worker_versions() -> anyhow::Result<()> {
    println!("{}", serde_json::to_string(&update_feed::FLOORS)?);
    Ok(())
}

/// Logs to stderr, whatever this runs as, because a worker's stdout is its protocol stream.
fn start_log(role: &Role) -> anyhow::Result<()> {
    let directives = std::env::var(protocol::paths::ENV_LOG).ok();
    let log = logging::Log::new(logging::Levels::new(directives.as_deref()));
    // As one that dials its hub from another machine is, whose stderr no hub keeps.
    if let Role::Worker { log: Some(file), .. } = role {
        return Ok(log.json_to(std::sync::Arc::new(open_log(file)?)).start()?);
    }
    let has_a_file = match role {
        Role::Hub { .. } | Role::Worker { .. } | Role::Delete { .. } | Role::ComputerHelper => {
            !std::io::stderr().is_terminal()
        }
        Role::CodexCredential
        | Role::GitCredential { .. }
        | Role::WorkerVersions
        | Role::PrintEnvironment
        | Role::StartInSession { .. }
        | Role::Preflight { .. }
        | Role::EndWorker { .. } => false,
    };
    Ok(if has_a_file { log.json_to(std::io::stderr) } else { log.text_to(std::io::stderr) }.start()?)
}

pub(crate) fn open_log(path: &std::path::Path) -> anyhow::Result<std::fs::File> {
    use anyhow::Context as _;
    if let Some(dir) = path.parent() {
        private_files::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    private_files::file_options()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

fn delete(paths: &[PathBuf]) -> anyhow::Result<()> {
    let failed = worker::delete_trees(paths);
    for (path, e) in &failed {
        tracing::error!(
            name: "worktree.undeleted",
            path = %path.display(),
            error = %e,
            "Couldn't delete a worktree moved aside"
        );
    }
    anyhow::ensure!(failed.is_empty(), "{} of {} weren't deleted", failed.len(), paths.len());
    Ok(())
}

fn command(build: protocol::Build) -> clap::Command {
    Args::command().version(build.version())
}

fn parse(build: protocol::Build) -> Args {
    Args::from_arg_matches(&command(build).get_matches()).unwrap_or_else(|e| e.exit())
}

/// Clap refuses both at once.
fn hub_start(on_demand: bool, service: bool) -> HubStart {
    match (on_demand, service) {
        (true, _) => HubStart::OnDemand,
        (_, true) => HubStart::AsService,
        _ => HubStart::ByHand,
    }
}

fn agent_binary(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable).filter(|bin| !bin.is_empty()).map(PathBuf::from)
}

fn agent_clis() -> agents_managed::AgentClis {
    let root = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        let folder = if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" };
        std::env::var_os(protocol::paths::HOME_VAR).map(|home| PathBuf::from(home).join(folder))
    };
    agents_managed::AgentClis::new(
        root.map(|root| root.join(protocol::paths::DIR_NAME).join(protocol::paths::AGENTS_DIR)),
        agent_binary(worker::ENV_CLAUDE_BIN),
        agent_binary(worker::ENV_CODEX_BIN),
        agent_binary(worker::ENV_ANTIGRAVITY_BIN),
    )
}

pub fn run(config: Config) -> anyhow::Result<ExitCode> {
    // First, whatever this runs as, so nothing it starts has them.
    forget_a_parent_claude_session();
    process::unblock_signals();
    // Before anything is started, since the hub learns that a worker has exited when its output ends.
    process::keep_stdio_from_children();
    // So a client removing the copies of the daemon that nothing runs from leaves this one. One that can't be marked
    // is being removed just then, so it goes on unmarked.
    let _running_from = std::env::current_exe().and_then(|program| process::RunningFrom::mark(&program)).ok();
    let args = parse(config.build);
    if let Role::Hub { service: true, .. } = args.role
        && let Ok(paths) = protocol::paths::resolve(|name| std::env::var(name).ok())
    {
        service_log::begin_anew_if_long(&paths.log);
    }
    start_log(&args.role)?;
    let clis = agent_clis();
    // A worker that detaches runs nothing in a workspace, and passes them on to the worker it starts, which forgets
    // them itself.
    let detaches = matches!(args.role, Role::Worker { detach: true, .. });
    if matches!(args.role, Role::Worker { .. } | Role::Preflight { .. }) && !detaches {
        forget_hub_variables(config.also_forgotten);
    }
    let logs_to_its_file = matches!(args.role, Role::Worker { log: Some(_), .. });
    let ran = match args.role {
        Role::Hub { on_demand, service } => return hub_role::run(hub_start(on_demand, service), config),
        Role::CodexCredential => return Ok(agents::codex::print_credential(|name| std::env::var(name).ok())?),
        Role::GitCredential { dir, action } => Ok(worker::answer_credential_request(
            &dir,
            &action,
            std::io::stdin().lock(),
            std::io::stdout(),
            std::io::stderr(),
        )?),
        Role::Preflight { agent, checkout } => preflight::run(agent, &checkout, &clis),
        Role::WorkerVersions => say_worker_versions(),
        Role::EndWorker { state_dir, now } => {
            Ok(crate::runtime::run_to_end(providers::local::end_worker_in(&state_dir, now))?)
        }
        Role::PrintEnvironment => Ok(process::print_environment(std::env::vars_os(), &mut std::io::stdout().lock())?),
        Role::StartInSession { asked } => Err(process::exec_in_session(&asked).into()),
        Role::Delete { paths } => delete(&paths),
        Role::ComputerHelper => Ok(crate::runtime::run_to_end(computer_helper::serve(
            tokio::io::BufReader::new(tokio::io::stdin()),
            tokio::io::stdout(),
        ))??),
        Role::Worker { reach, log, detach, workspaces_root, state_dir, clones_dir } => worker_role::run(
            reach.transport(log.filter(|_| detach)),
            worker_role::Given { workspaces_root, state_dir, clones_dir, clis, config },
        ),
    };
    // Its stderr may not be kept, so it says why it stopped where it says the rest.
    if let Err(e) = &ran
        && logs_to_its_file
    {
        tracing::error!(name: "worker.failed", error = format!("{e:#}"), "The worker stopped on an error");
    }
    ran.map(|()| ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_the_daemon_says_is_the_line_its_checked_by() {
        let said = command(protocol::Build::UNSTAMPED).render_version();

        assert_eq!(said.trim_end(), protocol::paths::daemon_version_line(protocol::Build::UNSTAMPED.version()));
    }
}

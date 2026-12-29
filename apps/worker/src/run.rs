use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};

use crate::worker_reach::WorkerReach;
use crate::{Config, worker_role};

#[derive(Parser)]
#[command(name = protocol::paths::WORKER_NAME, about = "Runs a workspace worker")]
#[command(after_help = include_str!("../../../tools/package/minicbor.txt"))]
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
    /// Answers one of AWS's tools as its `credential_process`, with the role of the project of the worker whose files
    /// are in `dir`.
    #[command(hide = true)]
    AwsCredential { dir: PathBuf },
    /// Run by the login shell a hub asks for the environment the profile gives, so reading it needs none of the
    /// machine's programs, such as its `env`.
    #[command(hide = true, name = process::PRINTS_ENVIRONMENT)]
    PrintEnvironment,
    /// Run by a Mac's hub to print what macOS lets its agents do, in a new process each time, since a running one can
    /// miss what was allowed after it started.
    #[command(hide = true, name = macos_permissions::CHECKS_PERMISSIONS)]
    CheckPermissions,
    /// Run by a worker to start a terminal's shell on its PTY, or by `worker --detach`
    /// to start the worker, apart from itself, so none of them forks. It leads a new session, then runs the program in
    /// its place.
    #[command(hide = true, name = process::STARTS_IN_A_SESSION)]
    StartInSession {
        /// What to start, and where, as `process::Detached` and `process::OnPty` write it.
        #[arg(raw = true)]
        asked: Vec<OsString>,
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
    Worker {
        #[command(flatten)]
        reach: WorkerReach,
        /// Where the worker writes its log, in place of stderr, added to the end.
        #[arg(long)]
        log: Option<PathBuf>,
        /// Start the worker apart from whatever ran this, and return once it has started, so it outlives it, such as a
        /// hub that restarts, or a command run in a VM, whose session ends with it. It logs to `--log`, which takes
        /// its stderr too.
        #[arg(long, requires = "log")]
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

/// A hub started from inside a Claude session, such as by an agent, passes it on to everything the worker starts, and a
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

/// Logs to stderr, whatever this runs as, because a command's stdout is its answer.
fn start_log(role: &Role) -> anyhow::Result<Option<std::sync::Arc<worker::Metrics>>> {
    let directives = std::env::var(protocol::paths::ENV_LOG).ok();
    let piped = !std::io::stderr().is_terminal();
    let (service, json) = match role {
        Role::Worker { .. } => ("roundhouse-worker", piped),
        Role::ComputerHelper => ("roundhouse-computer-helper", piped),
        Role::Delete { .. } => ("roundhouse-daemon", piped),
        Role::CodexCredential
        | Role::GitCredential { .. }
        | Role::AwsCredential { .. }
        | Role::PrintEnvironment
        | Role::CheckPermissions
        | Role::StartInSession { .. }
        | Role::EndWorker { .. } => ("roundhouse-daemon", false),
    };
    let log = telemetry_sdk::Telemetry::new(service, directives.as_deref());
    let metrics =
        matches!(role, Role::Worker { detach: false, .. }).then(|| std::sync::Arc::new(worker::Metrics::default()));
    let log =
        if let Some(queue) = metrics.clone() { log.metrics_to_hub(move |bytes| queue.enqueue(bytes)) } else { log };
    // As one that dials its hub from another machine is, whose stderr no hub keeps.
    if let Role::Worker { log: Some(file), .. } = role {
        log.json_to(std::sync::Arc::new(open_log(file)?)).start()?;
    } else {
        if json { log.json_to(std::io::stderr) } else { log.text_to(std::io::stderr) }.start()?;
    }
    Ok(metrics)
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
    // Existing providers install this executable as roundhoused and compare its exact version line.
    let mut cli = command(build);
    if std::env::args_os().next().as_deref().and_then(|arg| std::path::Path::new(arg).file_stem())
        == Some(std::ffi::OsStr::new(protocol::paths::DAEMON_NAME))
    {
        cli = cli.name(protocol::paths::DAEMON_NAME);
    }
    Args::from_arg_matches(&cli.get_matches()).unwrap_or_else(|e| e.exit())
}

fn agent_binary(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable).filter(|bin| !bin.is_empty()).map(PathBuf::from)
}

fn agent_clis() -> agents_managed::AgentClis {
    agents_managed::AgentClis::new(
        protocol::paths::agent_cache(|name| std::env::var_os(name)),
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
    let exe = std::env::current_exe()?;
    // A local worker can outlive the hub. Cleanup claims the hub executable before removing
    // the entire bundle, including the helpers that this worker can still launch.
    let _running_from = protocol::paths::DaemonFiles::hub_for_worker(&exe, std::path::Path::is_file)
        .and_then(|hub| process::RunningFrom::mark(&hub).ok());
    let args = parse(config.build);
    let metrics = start_log(&args.role)?;
    let clis = agent_clis();
    // A worker that detaches runs nothing in a workspace, and passes them on to the worker it starts, which forgets
    // them itself.
    let detaches = matches!(args.role, Role::Worker { detach: true, .. });
    if matches!(args.role, Role::Worker { .. }) && !detaches {
        forget_hub_variables(config.also_forgotten);
    }
    let logs_to_its_file = matches!(args.role, Role::Worker { log: Some(_), .. });
    let ran = match args.role {
        Role::CodexCredential => return Ok(agents::codex::print_credential(|name| std::env::var(name).ok())?),
        Role::GitCredential { dir, action } => Ok(worker::answer_credential_request(
            &dir,
            &action,
            std::io::stdin().lock(),
            std::io::stdout(),
            std::io::stderr(),
        )?),
        Role::AwsCredential { dir } => {
            return Ok(worker::print_aws_credentials(&dir, std::io::stdout().lock(), std::io::stderr().lock())?);
        }
        Role::EndWorker { state_dir, now } => {
            Ok(process::run_to_end(providers::local::end_worker_in(&state_dir, now))?)
        }
        Role::PrintEnvironment => Ok(process::print_environment(std::env::vars_os(), &mut std::io::stdout().lock())?),
        Role::CheckPermissions => Ok(macos_permissions::Standings::check().print(&mut std::io::stdout().lock())?),
        Role::StartInSession { asked } => Err(process::exec_in_session(&asked).into()),
        Role::Delete { paths } => delete(&paths),
        Role::ComputerHelper => Ok(process::run_to_end(computer_helper::serve(
            tokio::io::BufReader::new(tokio::io::stdin()),
            tokio::io::stdout(),
        ))??),
        Role::Worker { reach, log, detach, workspaces_root, state_dir, clones_dir } => worker_role::dial(
            worker_role::Given { workspaces_root, state_dir, clones_dir, clis, config, metrics },
            reach.dial(log.filter(|_| detach)),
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
    fn an_installed_hub_can_check_the_version_of_a_new_worker() {
        let build = protocol::StampedBuild::new("0.1.42", 42).unwrap();
        let reply = command(build.into()).try_get_matches_from(["roundhouse-worker", "--version"]).unwrap_err();

        assert_eq!(reply.kind(), clap::error::ErrorKind::DisplayVersion);
        let said = reply.to_string();
        assert_eq!(said.trim(), "roundhouse-worker 0.1.42");
        assert_eq!(said.trim(), protocol::paths::worker_version_line(build.version()));
    }
}

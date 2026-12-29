use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand};
use protocol::client::HubStart;
use protocol::client::system_permissions::MacOsHubStart;

use crate::{Config, hub_role, log_file};

#[derive(Parser)]
#[command(name = protocol::paths::DAEMON_NAME, about = "Runs the Roundhouse hub")]
#[command(after_help = include_str!("../../../tools/package/minicbor.txt"))]
// Standalone archives ship without notice files, so the daemon carries them in its long help.
#[command(after_long_help = concat!(
    include_str!("../../../tools/package/minicbor.txt"),
    "\n",
    include_str!("../../../tools/package/zstd.txt"),
    "\n",
    include_str!("../../../tools/package/duckdb.txt")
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
        /// Write to the log in the data directory, rather than to standard output and error, as a hub a Mac's launcher
        /// starts has to.
        #[arg(long)]
        own_log: bool,
    },
    /// Prints this build's two floors, as `update_feed::Floors` has them, for the release workflow to write in the
    /// update feed.
    #[command(hide = true)]
    Floors,
    /// Start the hub in a new session, apart from the client.
    #[command(hide = true, name = process::STARTS_IN_A_SESSION)]
    StartInSession {
        #[arg(raw = true)]
        asked: Vec<OsString>,
    },
    #[command(hide = true, name = process::PRINTS_ENVIRONMENT)]
    PrintEnvironment,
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

/// Only a Mac's launcher has a hub keep its own log, which tells it from a hub the app started without one.
fn mac_start(start: HubStart, own_log: bool) -> Option<MacOsHubStart> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    match start {
        HubStart::OnDemand if own_log => Some(MacOsHubStart::Launcher),
        HubStart::OnDemand => Some(MacOsHubStart::App),
        HubStart::AsService => Some(MacOsHubStart::Service),
        HubStart::ByHand => None,
    }
}

pub fn run(config: Config) -> anyhow::Result<ExitCode> {
    // Never pass the parent Claude session on to a worker or an agent.
    for name in agents::claude::PARENT_SESSION_ENV {
        // SAFETY: main calls this before starting any other threads.
        unsafe { std::env::remove_var(name) };
    }
    process::unblock_signals();
    // Before anything is started, since the hub learns that a worker has exited when its output ends.
    process::keep_stdio_from_children();
    // So a client removing the copies of the daemon that nothing runs from leaves this one. One that can't be marked
    // is being removed just then, so it goes on unmarked.
    let _running_from = std::env::current_exe().and_then(|program| process::RunningFrom::mark(&program)).ok();
    let args = parse(config.build);
    if let Role::Hub { service, own_log, .. } = args.role
        && let Ok(paths) = protocol::paths::resolve(|name| std::env::var(name).ok())
    {
        if own_log {
            log_file::write_to(&paths.log).with_context(|| format!("opening {}", paths.log.display()))?;
        } else if service {
            log_file::begin_anew_if_long(&paths.log);
        }
    }
    match args.role {
        Role::Hub { on_demand, service, own_log } => {
            let directives = std::env::var(protocol::paths::ENV_LOG).ok();
            let metrics = hub::ProcessMetrics::default();
            let sink = metrics.clone();
            let log = telemetry_sdk::Telemetry::new("roundhouse-hub", directives.as_deref())
                .metrics_to_hub(move |bytes| sink.submit(&bytes));
            if std::io::stderr().is_terminal() { log.text_to(std::io::stderr) } else { log.json_to(std::io::stderr) }
                .start()?;
            let start = hub_start(on_demand, service);
            return hub_role::run(start, mac_start(start, own_log), config, metrics);
        }
        Role::Floors => println!("{}", serde_json::to_string(&update_feed::FLOORS)?),
        Role::PrintEnvironment => process::print_environment(std::env::vars_os(), &mut std::io::stdout().lock())?,
        Role::StartInSession { asked } => return Err(process::exec_in_session(&asked).into()),
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_hub_can_check_the_version_of_a_new_daemon() {
        let build = protocol::StampedBuild::new("0.1.42", 42).unwrap();
        let reply = command(build.into()).try_get_matches_from(["roundhoused", "--version"]).unwrap_err();

        assert_eq!(reply.kind(), clap::error::ErrorKind::DisplayVersion);
        let said = reply.to_string();
        assert_eq!(said.trim(), "roundhoused 0.1.42");
        assert_eq!(said.trim(), protocol::paths::daemon_version_line(build.version()));
    }
}

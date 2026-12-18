use anyhow::Context;
use client_core::{Connection, ControlConnection, Introduction};
use local_hub::service::{self, Definition, Manager};
use local_hub::{ConnectError, Daemon, Starting};
use protocol::client::{HubStart, HubStatus};
use protocol::paths::Paths;
use protocol::versions::Versions;

use crate::args::{Acts, Args, Cmd, HubCmd};
use crate::hubs_build;
use crate::whose_hub::{self, Typed};

/// Before starting a missing hub, check whether this machine's service belongs to someone else.
fn connect(paths: &Paths, control: ControlConnection, starting: Starting) -> anyhow::Result<Connection> {
    let cli = Introduction { control, .."cli".into() };
    let daemon = Daemon::find(crate::BUILD).context("finding the daemon next to this binary")?;
    match local_hub::connect(paths, &daemon, cli.clone(), Starting::Never) {
        Err(ConnectError::NoneStarted) if starting == Starting::IfNoneRuns => {}
        connected => return connected.context("connecting to the hub"),
    }
    if let Some(served) = whose_hub::anothers_service(paths)? {
        anyhow::bail!(whose_hub::anothers_hub(&served, &Typed::here(), whose_hub::by_sudo().as_deref()));
    }
    local_hub::connect_or_start(paths, &daemon, cli).context("connecting to the hub")
}

/// `typed` is what was typed as this build takes it. What it can't take, the build its caller's hub is on may, as a
/// command added since this build, so that build is handed it, and answers `--help` and `--version` as itself. This
/// build says why it can't only where there's no such build.
pub(crate) fn run(typed: Result<Args, clap::Error>) -> anyhow::Result<()> {
    let paths = protocol::paths::resolve(|name| std::env::var(name).ok()).map_err(anyhow::Error::msg);
    let args = match typed {
        Ok(args) => args,
        Err(not_taken) => {
            if let Ok(paths) = &paths {
                hubs_build::hand_over(paths)?;
            }
            not_taken.exit()
        }
    };
    // Its caller's own paths, or why they have none, which only a command that looks for them says. A command for
    // another user's hub looks for none of its caller's paths. So it runs where they have no home named, as root has
    // none where a machine's service manager runs a script.
    let own = match args.command.acts() {
        Acts::ForAnother => paths,
        Acts::AsThisBuild => paths.and_then(owned),
        Acts::AsTheHubsBuild => paths.and_then(owned).and_then(|paths| {
            hubs_build::hand_over(&paths)?;
            Ok(paths)
        }),
    };
    match args.command {
        // Don't start a hub just to report that none is running, or to stop it.
        Cmd::Hub(command) => hub_command(own, &command),
        Cmd::Device(command) => {
            crate::device::device_command(&connect(&own?, command.control(), Starting::IfNoneRuns)?, command)
        }
    }
}

fn owned(paths: Paths) -> anyhow::Result<Paths> {
    whose_hub::check_owner(&paths, &Typed::here())?;
    Ok(paths)
}

/// `own` is the caller's paths, or why they have none, for each command that acts on their hub to ask for.
fn hub_command(own: anyhow::Result<Paths>, command: &HubCmd) -> anyhow::Result<()> {
    match command {
        HubCmd::Status => admin_command(&own?, Admin::Status),
        HubCmd::Stop => admin_command(&own?, Admin::Stop),
        HubCmd::Update => admin_command(&own?, Admin::Update),
        HubCmd::Install { user, auto_update } => crate::service::install(user.as_deref(), *auto_update),
        HubCmd::Uninstall => crate::service::uninstall(),
        HubCmd::Place => crate::service::place(&own?),
        HubCmd::Running => crate::service::print_running(&own?),
        HubCmd::AutoUpdate { on } => crate::service::print_auto_update(&own?, *on),
    }
}

#[derive(Clone, Copy)]
enum Admin {
    Status,
    Stop,
    Update,
}

/// Runs an admin command through [`local_hub::admin`], so these work on a hub of any version.
fn admin_command(paths: &Paths, command: Admin) -> anyhow::Result<()> {
    let hub = match local_hub::admin(paths) {
        Ok(hub) => hub,
        Err(client_core::ClientError::Io(e))
            if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) =>
        {
            println!("{}", no_hub(paths)?);
            return Ok(());
        }
        Err(e) => return Err(e).context("connecting to the hub"),
    };
    match command {
        Admin::Status => {
            let status = hub.status()?;
            println!(
                "pid {}  version {}  protocol {}  {} worker(s)  {} session(s) running, waits aside  {} client(s)  {}",
                status.pid,
                status.hub_version,
                status.protocol_version,
                status.workers,
                status.running_sessions,
                status.clients,
                started(status.start()),
            );
            if status.keeping_awake {
                println!("keeping this machine awake while there's work");
            }
            if status.hub_version != crate::BUILD.version() {
                println!("this client is version {}", crate::BUILD.version());
            }
            let speaks = Versions::from_hello(status.protocol_version, status.oldest_protocol_version);
            if !speaks.speaks(protocol::client::CLIENT_PROTOCOL_VERSION) {
                println!(
                    "this client speaks protocol {}, so it can only stop that hub",
                    protocol::client::CLIENT_PROTOCOL_VERSION
                );
            } else if status.start() == HubStart::AsService {
                // The service can exit between inspection and reading its offer.
                let client = connect(paths, ControlConnection::OnlyOnSix, Starting::Never)?;
                println!("{}", crate::updates::status(&client)?);
            }
        }
        Admin::Update => update_hub(paths, &hub.status()?)?,
        Admin::Stop => {
            // Asked first, since a hub that has stopped can't say.
            let status = hub.status()?;
            hub.stop()?;
            println!("{}", stopped(status.running_sessions));
            if status.start() == HubStart::AsService
                && let Some(manager) = Manager::THIS
            {
                println!("its service keeps it stopped until it's started again, with \"{}\"", manager.start_command());
            }
        }
    }
    Ok(())
}

fn no_hub(paths: &Paths) -> anyhow::Result<String> {
    if let Some(manager) = service::installed_for(Definition::of_this_machine().as_ref(), &paths.data_dir)? {
        return Ok(ConnectError::ServiceStopped(manager).to_string());
    }
    match whose_hub::anothers_service(paths)? {
        Some(served) => Ok(whose_hub::anothers_hub(&served, &Typed::here(), whose_hub::by_sudo().as_deref())),
        None => Ok("no hub is running".to_owned()),
    }
}

fn started(start: HubStart) -> &'static str {
    match start {
        HubStart::ByHand => "started by hand",
        HubStart::OnDemand => "started on demand",
        HubStart::AsService => "installed as a service",
    }
}

fn update_hub(paths: &Paths, status: &HubStatus) -> anyhow::Result<()> {
    if status.start() != HubStart::AsService {
        println!("only a hub installed as a service updates from here, and this one was {}", started(status.start()));
        return Ok(());
    }
    println!("{}", crate::updates::update(&connect(paths, ControlConnection::Required, Starting::IfNoneRuns)?)?);
    Ok(())
}

/// `agents` leaves out one only waiting on its pull request, since the next hub keeps the wait.
fn stopped(agents: u32) -> String {
    match agents {
        0 => "hub stopped".to_string(),
        1 => "hub stopped, with the 1 agent at work on it, which picks up its conversation at its next prompt"
            .to_string(),
        n => format!(
            "hub stopped, with the {n} agents at work on it, which pick up their conversations at their next prompts"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::stopped;

    #[test]
    fn stopping_the_hub_says_how_many_agents_it_stopped() {
        assert_eq!(stopped(0), "hub stopped");
        assert!(
            stopped(1).starts_with("hub stopped, with the 1 agent at work on it, which picks up"),
            "{}",
            stopped(1)
        );
        assert!(stopped(3).starts_with("hub stopped, with the 3 agents at work on it"), "{}", stopped(3));
    }
}

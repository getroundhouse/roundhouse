use anyhow::Context;
use client_core::{Connection, ControlConnection, Introduction};
use client_dial::ClientRuntime;
use local_hub::service::{self, Definition, Manager};
use local_hub::{ConnectError, Daemon, Starting};
use protocol::client::{HubStart, HubStatus};
use protocol::paths::Paths;
use tokio::runtime::Handle;

use crate::args::{Acts, Args, Cmd, HubCmd};
use crate::hubs_build;
use crate::whose_hub::{self, Typed};

/// Before starting a missing hub, check whether this machine's service belongs to someone else.
fn connect(runtime: &Handle, paths: &Paths) -> anyhow::Result<Connection> {
    let cli = Introduction { control: ControlConnection::Omit, .."cli".into() };
    let daemon =
        Daemon::find(crate::BUILD, |name| std::env::var_os(name)).context("finding the daemon next to this binary")?;
    match local_hub::connect(runtime, paths, &daemon, cli.clone(), Starting::Never) {
        Err(ConnectError::NoneStarted) => {}
        connected => return connected.context("connecting to the hub"),
    }
    if let Some(served) = whose_hub::anothers_service(paths)? {
        anyhow::bail!(whose_hub::anothers_hub(&served, &Typed::here(), whose_hub::by_sudo().as_deref()));
    }
    local_hub::connect_or_start(runtime, paths, &daemon, cli).context("connecting to the hub")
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
    let runtime = ClientRuntime::new("roundhouse-cli").context("starting the client runtime")?;
    match args.command {
        // Don't start a hub just to report that none is running, or to stop it.
        Cmd::Hub(command) => hub_command(runtime.handle(), own, &command),
        Cmd::Device(command) => {
            let connection = connect(runtime.handle(), &own?)?;
            crate::device::device_command(runtime.handle(), &connection, command)
        }
    }
}

fn owned(paths: Paths) -> anyhow::Result<Paths> {
    whose_hub::check_owner(&paths, &Typed::here())?;
    Ok(paths)
}

/// `own` is the caller's paths, or why they have none, for each command that acts on their hub to ask for.
fn hub_command(runtime: &Handle, own: anyhow::Result<Paths>, command: &HubCmd) -> anyhow::Result<()> {
    match command {
        HubCmd::Status => running_hub(runtime, &own?, Running::Status),
        HubCmd::Stop => running_hub(runtime, &own?, Running::Stop),
        HubCmd::Restart => running_hub(runtime, &own?, Running::Restart),
        HubCmd::Update => running_hub(runtime, &own?, Running::Update),
        HubCmd::Install { user, auto_update } => crate::service::install(user.as_deref(), *auto_update),
        HubCmd::Uninstall => crate::service::uninstall(),
        HubCmd::Place => crate::service::place(&own?),
        HubCmd::Running => crate::service::print_running(runtime, &own?),
        HubCmd::AutoUpdate { on } => crate::service::print_auto_update(runtime, &own?, *on),
    }
}

#[derive(Clone, Copy)]
enum Running {
    Status,
    Stop,
    Restart,
    Update,
}

fn running_hub(runtime: &Handle, paths: &Paths, command: Running) -> anyhow::Result<()> {
    let connected = local_hub::connect_running(runtime, paths, "cli");
    let hub = match connected {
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
        Running::Status => {
            let status = hub.hub_status()?;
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
            if status.start() == HubStart::AsService {
                println!("{}", crate::updates::status(&hub)?);
            }
        }
        Running::Restart => println!("{}", restart_hub(&hub)?),
        Running::Update => update_hub(&hub, &hub.hub_status()?)?,
        Running::Stop => {
            // Asked first, since a hub that has stopped can't say.
            let status = hub.hub_status()?;
            hub.stop_hub()?;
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

fn restart_hub(hub: &Connection) -> anyhow::Result<&'static str> {
    let status = hub.hub_status()?;
    if status.start() != HubStart::AsService {
        anyhow::bail!(
            "only a hub installed as a service can restart from here, and this one was {}",
            started(status.start())
        );
    }
    hub.request_restart().context("couldn't confirm whether the hub received the restart request")?;
    Ok("hub restart requested")
}

fn update_hub(hub: &Connection, status: &HubStatus) -> anyhow::Result<()> {
    if status.start() != HubStart::AsService {
        println!("only a hub installed as a service updates from here, and this one was {}", started(status.start()));
        return Ok(());
    }
    println!("{}", crate::updates::update(hub)?);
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
    use test_hub::{HubBuild, TestHub};

    use super::{restart_hub, stopped};

    #[test]
    fn only_a_service_is_asked_to_restart_and_no_hub_is_stopped() {
        for (build, disconnects) in [
            (HubBuild::default(), false),
            (HubBuild::on_demand(), false),
            (HubBuild::as_service(), false),
            (HubBuild::as_service(), true),
        ] {
            let service = build.start == protocol::client::HubStart::AsService;
            let hub = TestHub::builder().build_info(build).build();
            let client = hub.connector_with_seven()(&"cli".into()).unwrap();
            if disconnects {
                hub.wire().disconnect_after_next_seven("Hub.restart");
            }

            let result = restart_hub(&client);

            assert_eq!(result.is_ok(), service && !disconnects, "{result:?}");
            assert_eq!(hub.asked().count("Hub.restart"), usize::from(service));
            assert_eq!(hub.asked().count("Hub.shutdown"), 0);
        }
    }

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

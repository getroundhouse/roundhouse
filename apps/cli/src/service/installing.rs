use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Context;
use client_core::hub_is_missing;
use local_hub::service::Service;
use protocol::client::{HubStart, HubStatus};
use protocol::paths::{self, DaemonFiles, Paths};

use super::manager;
use super::service_user::{self, ServiceUser};

/// A hub that migrates a large database as it starts can take a while to listen.
const STARTING: Duration = Duration::from_secs(30);

/// A hub the app started on that data directory is stopped only once the service is defined, so the app starts no
/// other in its place.
pub(crate) fn install(user: &str) -> anyhow::Result<()> {
    let service_user = ServiceUser::named(user)?;
    anyhow::ensure!(service_user::is_administrator(), "registering a service takes an administrator. Run it with sudo");
    let build = crate::BUILD.stamped().context("only a build stamped with its version can be installed")?;
    let this = std::env::current_exe().context("finding this program")?;
    let daemon = DaemonFiles::beside(&this, Path::is_file);
    check_daemon(&daemon.program())?;
    let paths = paths_of(&service_user)?;
    // Before anything changes, so one started by hand is refused with nothing left half done.
    if let Some(status) = running(&paths)? {
        handed_over(status.start(), status.pid)?;
    }
    place_as(&service_user, &this)?;
    manager::define(&service_of(&service_user, &paths, &daemon))?;
    stop_the_apps_hub(&paths)?;
    manager::start()?;
    let status = answered(&paths).context("waiting for the service's hub to start")?;
    println!("installed build {} as a service, running as {user}, which started its hub", build.version());
    println!("pid {}  version {}", status.pid, status.hub_version);
    println!("its log is {}", paths.log.display());
    let cli = paths.service_current().join(paths::cli_file());
    println!("pair a device with it: sudo -u {user} -H '{}' device pair", cli.display());
    Ok(())
}

pub(crate) fn uninstall() -> anyhow::Result<()> {
    anyhow::ensure!(service_user::is_administrator(), "removing a service takes an administrator. Run it with sudo");
    manager::unregister()?;
    println!("removed the service and stopped its hub. Its data and builds are still in its user's data directory");
    Ok(())
}

/// The service would run the daemon beside this program, so it has to be this build.
fn check_daemon(daemon: &Path) -> anyhow::Result<()> {
    let expected = paths::daemon_version_line(crate::BUILD.version());
    process::check_version(daemon, &expected)
        .with_context(|| format!("checking {}, which the service would run", daemon.display()))
}

/// Finds the service user's paths from their home directory alone, as their own commands find them.
fn paths_of(service_user: &ServiceUser) -> anyhow::Result<Paths> {
    let home = service_user.home.to_string_lossy().into_owned();
    paths::resolve(|name| (name == paths::HOME_VAR).then(|| home.clone())).map_err(anyhow::Error::msg)
}

/// Places this build as `service_user`, so what it makes is theirs and where their own commands look.
fn place_as(service_user: &ServiceUser, this: &Path) -> anyhow::Result<()> {
    let mut command = Command::new(this);
    command.args(["hub", "place"]).env_clear().env(paths::HOME_VAR, &service_user.home).current_dir(&service_user.home);
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    service_user.runs(&mut command);
    let output = command.stdin(Stdio::null()).output().context("placing this build as the hub's user")?;
    anyhow::ensure!(
        output.status.success(),
        "placing this build as {} failed: {}",
        service_user.name,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Gives the hub the user's home, name and shell, and this process's `PATH`, which the service manager would otherwise
/// leave out or set its own way.
fn service_of(service_user: &ServiceUser, paths: &Paths, shipped: &DaemonFiles) -> Service {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut environment = vec![
        (paths::HOME_VAR, text(&service_user.home)),
        ("USER", service_user.name.clone()),
        ("LOGNAME", service_user.name.clone()),
        (paths::ENV_HOME, text(&paths.data_dir)),
        (paths::ENV_WORKSPACES, text(&paths.workspaces_root)),
    ];
    environment.extend(service_user.shell.clone().map(|shell| ("SHELL", shell)));
    environment.extend(std::env::var("PATH").ok().map(|path| ("PATH", path)));
    Service {
        user: service_user.name.clone(),
        program: shipped.in_service_build(&paths.service_current()).program(),
        working_dir: paths.data_dir.clone(),
        log: paths.log.clone(),
        environment,
    }
}

fn running(paths: &Paths) -> anyhow::Result<Option<HubStatus>> {
    match local_hub::admin(paths) {
        Ok(hub) => Ok(Some(hub.status().context("reading the running hub's status")?)),
        Err(e) if hub_is_missing(&e) => Ok(None),
        Err(e) => Err(e).context("connecting to the running hub"),
    }
}

/// The service's own hub isn't stopped, since registering it again replaces it.
fn handed_over(start: HubStart, pid: u32) -> anyhow::Result<bool> {
    match start {
        HubStart::OnDemand => Ok(true),
        HubStart::AsService => Ok(false),
        HubStart::ByHand => anyhow::bail!(
            "a hub started by hand is running on this data directory, pid {pid}, which the service's hub would need. \
             Stop it first, with \"roundhouse hub stop\" as its user"
        ),
    }
}

fn stop_the_apps_hub(paths: &Paths) -> anyhow::Result<()> {
    let Some(status) = running(paths)? else { return Ok(()) };
    if handed_over(status.start(), status.pid)? {
        local_hub::admin(paths)?.stop().context("stopping the hub the app started")?;
        println!("stopped the hub the app started, pid {}, to hand it to the service", status.pid);
    }
    Ok(())
}

/// A hub that answers as another, such as the app's still going, is waited past.
#[expect(clippy::disallowed_methods, reason = "the pace of looking again while the service's hub begins to listen")]
fn answered(paths: &Paths) -> anyhow::Result<HubStatus> {
    let deadline = Instant::now() + STARTING;
    loop {
        let read = local_hub::admin(paths).and_then(|hub| hub.status());
        match read {
            Ok(status) if is_the_services(status.start()) => return Ok(status),
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Ok(status) => anyhow::bail!("the hub that answers, pid {}, isn't the service's", status.pid),
            Err(e) => return Err(e.into()),
        }
    }
}

fn is_the_services(start: HubStart) -> bool {
    start == HubStart::AsService
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_stops_only_the_app_s_hub_and_refuses_over_one_started_by_hand() {
        assert!(handed_over(HubStart::OnDemand, 7).unwrap());
        assert!(!handed_over(HubStart::AsService, 7).unwrap());
        let refused = handed_over(HubStart::ByHand, 7).unwrap_err().to_string();
        assert!(refused.contains("started by hand") && refused.contains("pid 7"), "{refused}");
    }

    /// Its user is one every Unix has.
    #[cfg(unix)]
    #[test]
    fn a_service_runs_the_daemon_as_it_ships_through_the_link_to_its_build() {
        let root = ServiceUser::named("root").unwrap();
        let paths = paths_of(&root).unwrap();
        let unpacked = Path::new("unpacked");
        let plain = DaemonFiles::Program(unpacked.join(paths::daemon_file()));
        let bundle = DaemonFiles::bundle_in(unpacked);

        let runs = |shipped| service_of(&root, &paths, shipped).program;

        let current = paths.service_current();
        assert_eq!(runs(&plain), current.join("roundhoused"));
        assert_eq!(runs(&bundle), current.join("Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub"));
    }

    #[test]
    fn only_the_service_s_hub_answers_for_it() {
        assert!(is_the_services(HubStart::AsService));
        assert!(!is_the_services(HubStart::OnDemand));
        assert!(!is_the_services(HubStart::ByHand));
    }
}

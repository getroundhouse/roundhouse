use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context;
use local_hub::service::Service;
use protocol::StampedBuild;
use protocol::client::{HubStart, HubStatus};
use protocol::paths::{self, DaemonFiles, Paths};

use super::as_user::AsUser;
use super::manager;
use super::service_user::{self, ServiceUser};
use super::system_folder::{SystemFolder, make_for_everyone};
use crate::whose_hub::{self, Typed};

/// A hub that migrates a large database as it starts can take a while to listen.
const STARTING: Duration = Duration::from_secs(30);

/// What `hub install` and `hub uninstall` say there, and what each thing they'd ask of Windows says in their place.
pub(super) const NOT_ON_WINDOWS: &str = "installing a hub as a service isn't built on Windows yet";

/// A hub the app started on that data directory is stopped only once the service is defined, so the app starts no
/// other in its place. Only the system folder's copy of the build, and defining and starting the service, are done as
/// the administrator. What it asks of the user's hub, and what it makes in their data directory, it does as them, so
/// nothing there is root's.
pub(crate) fn install(named: Option<&str>) -> anyhow::Result<()> {
    let system = SystemFolder::of_this_machine().context(NOT_ON_WINDOWS)?;
    anyhow::ensure!(service_user::is_administrator(), "registering a service takes an administrator. Run it with sudo");
    make_for_everyone();
    let by_sudo = whose_hub::by_sudo();
    let user = hubs_user(named, by_sudo.as_deref())?;
    let service_user = ServiceUser::named(&user)?;
    let build = crate::BUILD.stamped().context("only a build stamped with its version can be installed")?;
    // With its links followed, since typed as the command on the PATH it's a link, and the daemon is beside the
    // program.
    let this = std::env::current_exe().and_then(|this| this.canonicalize()).context("finding this program")?;
    let daemon = DaemonFiles::beside(&this, Path::is_file);
    check_daemon(&daemon.program())?;
    let paths = paths_of(&service_user)?;
    let staged = system.stage(&build, &daemon, &this)?;
    let cli = staged.cli();
    let as_user = AsUser { user: &service_user, program: &cli };
    // Before anything else changes, so one started by hand is refused with nothing left half done.
    if let Err(refused) = refuse_a_hub_started_by_hand(&as_user) {
        system.discard(&staged);
        return Err(refused);
    }
    let command = system.publish(&staged)?;
    let stays = is_on_a_newer_build(&paths, &build)?;
    let runs = if stays {
        DaemonFiles::beside(&paths.service_current().join(paths::cli_file()), Path::is_file)
    } else {
        as_user.place()?;
        daemon
    };
    manager::define(&service_of(&service_user, &paths, &runs))?;
    stop_the_apps_hub(&as_user)?;
    manager::start()?;
    let status = answered(&as_user, &paths.log).context("waiting for the service's hub to start")?;
    println!("{}", installed(&user, build.version(), stays));
    println!("pid {}  version {}", status.pid, status.hub_version);
    println!("its log is {}", paths.log.display());
    println!("roundhouse is a command for every user here, at {}", command.display());
    println!("pair a device with it: {}", to_pair(&user, by_sudo.as_deref()));
    Ok(())
}

/// A first install that failed can leave the command with no service, so each is removed whether or not the other is
/// there.
pub(crate) fn uninstall() -> anyhow::Result<()> {
    let system = SystemFolder::of_this_machine().context(NOT_ON_WINDOWS)?;
    anyhow::ensure!(service_user::is_administrator(), "removing a service takes an administrator. Run it with sudo");
    let service = manager::unregister()?;
    let command = system.remove()?;
    println!("{}", uninstalled(service, command)?);
    Ok(())
}

/// What the uninstall says it removed, as `service` and `command` say whether each was there to remove.
fn uninstalled(service: bool, command: bool) -> anyhow::Result<String> {
    let removed = match (service, command) {
        (true, true) => "the service, which stopped its hub, and the roundhouse command",
        (true, false) => "the service, which stopped its hub",
        (false, true) => "the roundhouse command, which had no service",
        (false, false) => anyhow::bail!("no hub is installed as a service here"),
    };
    Ok(format!("removed {removed}. The hub's data and builds are still in its user's data directory"))
}

/// Who the hub runs as: whoever `--user` names, or else whoever ran `sudo`. Root only where it's named, since a hub
/// runs its agents as its user.
fn hubs_user(named: Option<&str>, by_sudo: Option<&str>) -> anyhow::Result<String> {
    match (named, by_sudo) {
        (Some(user), _) => Ok(user.to_owned()),
        (None, Some(user)) if !user.is_empty() && user != "root" => Ok(user.to_owned()),
        (None, _) => anyhow::bail!("say who the hub runs as, with --user <name>"),
    }
}

/// What the install says it did, as `user`, from build `version`. `stays` where the service's hub was on a newer build,
/// which it's left on.
fn installed(user: &str, version: &str, stays: bool) -> String {
    if stays {
        format!(
            "installed the service again, running as {user}, and left its hub on the build it was on, which is newer \
             than this one, {version}"
        )
    } else {
        format!("installed build {version} as a service, running as {user}, which started its hub")
    }
}

/// What whoever ran the install types to pair a device: just the command where the hub runs as them.
fn to_pair(user: &str, by_sudo: Option<&str>) -> String {
    let pair = Typed::of(&["roundhouse", "device", "pair"]);
    if by_sudo == Some(user) { pair.as_typed() } else { pair.as_user(user) }
}

fn refuse_a_hub_started_by_hand(as_user: &AsUser) -> anyhow::Result<()> {
    if let Some(status) = as_user.running()? {
        handed_over(status.start(), status.pid)?;
    }
    Ok(())
}

/// Whether the user's service is on a newer build than this one. A hub updates itself in its user's data directory, so
/// it gets ahead of the build the system folder keeps, and installing that one again would put the hub back on a build
/// that may not read what the newer one has written. Read as the administrator, which changes nothing of the user's.
fn is_on_a_newer_build(paths: &Paths, build: &StampedBuild) -> anyhow::Result<bool> {
    let current = paths.service_current();
    let on = match std::fs::read_link(&current) {
        Ok(on) => on,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e).with_context(|| format!("reading {}", current.display())),
    };
    let number = on.file_name().and_then(|name| StampedBuild::number_in_dir_name(&name.to_string_lossy()));
    Ok(number.is_some_and(|placed| placed > build.number()))
}

/// The service would run the daemon beside this program, so it has to be this build.
fn check_daemon(daemon: &Path) -> anyhow::Result<()> {
    let expected = paths::daemon_version_line(crate::BUILD.version());
    process::check_version(daemon, &expected)
        .with_context(|| format!("checking {}, which the service would run", daemon.display()))
}

/// Finds the service user's paths from only their home directory, as their own commands find them.
fn paths_of(service_user: &ServiceUser) -> anyhow::Result<Paths> {
    let home = service_user.home.to_string_lossy().into_owned();
    paths::resolve(|name| (name == paths::HOME_VAR).then(|| home.clone())).map_err(anyhow::Error::msg)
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

fn stop_the_apps_hub(as_user: &AsUser) -> anyhow::Result<()> {
    let Some(status) = as_user.running()? else { return Ok(()) };
    if handed_over(status.start(), status.pid)? {
        as_user.stop_hub()?;
        println!("stopped the hub the app started, pid {}, to hand it to the service", status.pid);
    }
    Ok(())
}

/// A hub that answers as another, such as the app's still going, is waited past.
#[expect(clippy::disallowed_methods, reason = "the pace of looking again while the service's hub begins to listen")]
fn answered(as_user: &AsUser, log: &Path) -> anyhow::Result<HubStatus> {
    let deadline = Instant::now() + STARTING;
    loop {
        match as_user.running() {
            Ok(Some(status)) if is_the_services(status.start()) => return Ok(status),
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Ok(Some(status)) => anyhow::bail!("the hub that answers, pid {}, isn't the service's", status.pid),
            Ok(None) => {
                anyhow::bail!("no hub answered within {} seconds. Its log is {}", STARTING.as_secs(), log.display())
            }
            Err(e) => return Err(e),
        }
    }
}

fn is_the_services(start: HubStart) -> bool {
    start == HubStart::AsService
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::testing::{link, paths_in};

    #[spec_link::spec("updates/installing-a-hub.md", "installing-can-run-with-nobody-there-to-answer-it")]
    #[test]
    fn a_hub_runs_as_whoever_is_named_or_else_whoever_ran_sudo_and_as_root_only_if_named() {
        assert_eq!(hubs_user(Some("agent"), Some("ada")).unwrap(), "agent");
        assert_eq!(hubs_user(None, Some("ada")).unwrap(), "ada");
        assert_eq!(hubs_user(Some("root"), None).unwrap(), "root");
        for by_sudo in [None, Some("root"), Some("")] {
            let refused = hubs_user(None, by_sudo).unwrap_err().to_string();
            assert!(refused.contains("--user <name>"), "{by_sudo:?}: {refused}");
        }
    }

    #[spec_link::spec(
        "updates/installing-a-hub.md",
        "once-a-hub-is-installed-every-user-of-the-machine-can-type-roundhouse"
    )]
    #[spec_link::spec("updates/installing-a-hub.md", "installing-can-run-with-nobody-there-to-answer-it")]
    #[test]
    fn whoever_installed_a_hub_is_told_how_to_pair_a_device_as_its_user() {
        assert_eq!(to_pair("ada", Some("ada")), "roundhouse device pair");
        assert_eq!(to_pair("agent", Some("ada")), "sudo -u agent -H roundhouse device pair");
        assert_eq!(to_pair("agent", None), "sudo -u agent -H roundhouse device pair");
    }

    /// As a hub that has updated itself is, when `hub install` is typed again from the command on the PATH.
    #[spec_link::spec("updates/installing-a-hub.md", "installing-again-leaves-the-hub-on-the-newest-release-it-has")]
    #[test]
    fn a_service_on_a_newer_build_than_the_one_installed_stays_on_it_and_the_install_says_so() {
        let this = StampedBuild::new("0.1.8", 8).unwrap();
        let on = |placed: Option<&str>| {
            let dir = tempfile::tempdir().unwrap();
            let paths = paths_in(dir.path());
            std::fs::create_dir_all(paths.service_builds_dir()).unwrap();
            if let Some(placed) = placed {
                link(placed, paths.service_current()).unwrap();
            }
            is_on_a_newer_build(&paths, &this).unwrap()
        };

        assert!(on(Some("0.1.9-9")));
        assert!(!on(Some("0.1.8-8")), "this build");
        assert!(!on(Some("0.1.7-7")), "an older build");
        assert!(!on(Some("somewhere")), "a link to no build");
        assert!(!on(None), "nothing placed");
        assert_eq!(
            installed("agent", "0.1.8", true),
            "installed the service again, running as agent, and left its hub on the build it was on, which is newer \
             than this one, 0.1.8"
        );
        assert_eq!(
            installed("agent", "0.1.8", false),
            "installed build 0.1.8 as a service, running as agent, which started its hub"
        );
    }

    #[spec_link::spec(
        "updates/installing-a-hub.md",
        "installing-takes-over-the-hub-the-app-started-for-that-user-and-uninstalling-hands-it-back"
    )]
    #[test]
    fn install_stops_only_the_app_s_hub_and_refuses_over_one_started_by_hand() {
        assert!(handed_over(HubStart::OnDemand, 7).unwrap());
        assert!(!handed_over(HubStart::AsService, 7).unwrap());
        let refused = handed_over(HubStart::ByHand, 7).unwrap_err().to_string();
        assert!(refused.contains("started by hand") && refused.contains("pid 7"), "{refused}");
    }

    /// Its user is one every Unix has.
    #[spec_link::spec("updates/updating-a-hub.md", "macos-asks-about-the-hub-once-and-not-again-after-each-update")]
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

    #[spec_link::spec(
        "updates/installing-a-hub.md",
        "installing-takes-over-the-hub-the-app-started-for-that-user-and-uninstalling-hands-it-back"
    )]
    #[test]
    fn only_the_service_s_hub_answers_for_it() {
        assert!(is_the_services(HubStart::AsService));
        assert!(!is_the_services(HubStart::OnDemand));
        assert!(!is_the_services(HubStart::ByHand));
    }

    #[spec_link::spec(
        "updates/installing-a-hub.md",
        "installing-takes-over-the-hub-the-app-started-for-that-user-and-uninstalling-hands-it-back"
    )]
    #[test]
    fn uninstalling_says_it_removed_the_service_and_the_command_and_left_the_hub_s_data() {
        let left = "The hub's data and builds are still in its user's data directory";

        let both = uninstalled(true, true).unwrap();
        let neither = uninstalled(false, false).unwrap_err().to_string();

        assert_eq!(both, format!("removed the service, which stopped its hub, and the roundhouse command. {left}"));
        assert_eq!(
            uninstalled(false, true).unwrap(),
            format!("removed the roundhouse command, which had no service. {left}")
        );
        assert_eq!(neither, "no hub is installed as a service here");
    }
}

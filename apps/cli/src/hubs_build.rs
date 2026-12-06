//! Handing a command over to the build a service's hub runs. A hub installed as a service updates itself, in its
//! user's data directory, and the `roundhouse` its user types is the one it was installed with, which only an
//! administrator replaces. Left to that build, a command would fall behind its hub, and two protocol breaks behind
//! could only stop it. So where a service runs the caller's hub, the command runs as the `roundhouse` of the build
//! the service is on.

#[cfg(any(unix, test))]
use std::path::{Path, PathBuf};

#[cfg(any(unix, test))]
use anyhow::Context as _;
#[cfg(any(unix, test))]
use local_hub::service::{self, Definition};
use protocol::paths::Paths;
#[cfg(any(unix, test))]
use protocol::paths::cli_file;

/// Runs the hub's build in this one's place, with what was typed, and returns only where there's none to hand over to.
#[cfg(unix)]
pub(crate) fn hand_over(paths: &Paths) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt as _;
    use std::os::unix::process::CommandExt as _;

    let this = std::env::current_exe().context("finding this program")?;
    let definition = Definition::of_this_machine();
    let owner = std::fs::metadata(&paths.data_dir).ok().map(|dir| dir.uid());
    let caller = crate::whose_hub::caller_id();
    let Some(build) = to_hand_over_to(definition.as_ref(), paths, &this, caller, owner)? else { return Ok(()) };
    let mut typed = std::env::args_os();
    let mut command = std::process::Command::new(&build);
    // Under the name it was typed by, which a command uses to say what to type.
    if let Some(name) = typed.next() {
        command.arg0(name);
    }
    let failed = command.args(typed).exec();
    Err(failed).with_context(|| format!("running the hub's build of this command, {}", build.display()))
}

/// Windows registers no hub as a service, so no build of one is there to hand over to.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of Unix's, which can fail")]
pub(crate) fn hand_over(_paths: &Paths) -> anyhow::Result<()> {
    Ok(())
}

/// The `roundhouse` of the build a service runs the caller's hub from, by its path with no link in it, or `None` where
/// this build is to run:
///
/// - Root's, since anything the data directory's user runs can put a program there, and it would run as root.
/// - Where no service runs the hub of the caller's data directory, which is then as old as the app or the checkout
///   this build came with.
/// - In a data directory the caller named that's another user's, whose programs are that user's.
/// - Where the build the service is on is this one, or holds no `roundhouse`.
///
/// `owner` is who the data directory belongs to, where it's there.
#[cfg(any(unix, test))]
fn to_hand_over_to(
    definition: Option<&Definition>,
    paths: &Paths,
    this: &Path,
    caller: u32,
    owner: Option<u32>,
) -> anyhow::Result<Option<PathBuf>> {
    if caller == 0 || owner != Some(caller) || service::installed_for(definition, &paths.data_dir)?.is_none() {
        return Ok(None);
    }
    let placed = paths.service_current().join(cli_file());
    let build = match placed.canonicalize() {
        Ok(build) => build,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| format!("finding the hub's build of this command, {}", placed.display()));
        }
    };
    let this = this.canonicalize().with_context(|| format!("finding this program, {}", this.display()))?;
    Ok((build != this).then_some(build))
}

#[cfg(test)]
mod tests {
    use local_hub::service::{Manager, Service, launchd};
    use protocol::paths::{ENV_HOME, HOME_VAR, resolve};

    use super::*;
    use crate::service::testing::link;

    const CALLER: u32 = 501;

    /// A machine whose service runs the hub of a data directory, on a build that's been placed there.
    struct Machine {
        dir: tempfile::TempDir,
        paths: Paths,
        definition: Definition,
    }

    impl Machine {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let paths = paths_in(dir.path(), "data");
            let build = paths.service_builds_dir().join("0.1.9-7");
            std::fs::create_dir_all(&build).unwrap();
            std::fs::write(build.join(cli_file()), "the hub's build").unwrap();
            link("0.1.9-7", paths.service_current()).unwrap();
            let definition = Definition { manager: Manager::Launchd, path: dir.path().join("hub.plist") };
            std::fs::write(&definition.path, launchd::launch_daemon(&service_of(&paths))).unwrap();
            Self { dir, paths, definition }
        }

        /// The path of the placed build's `roundhouse` with no link in it. On a Mac, the temporary directory is under
        /// `/var`, a link to `/private/var`.
        fn placed(&self) -> PathBuf {
            self.paths.service_builds_dir().canonicalize().unwrap().join("0.1.9-7").join(cli_file())
        }

        /// A `roundhouse` of another build, as the one on the PATH is.
        fn installed_with(&self) -> PathBuf {
            let program = self.dir.path().join(cli_file());
            std::fs::write(&program, "the build it was installed with").unwrap();
            program
        }

        fn handed(&self, this: &Path, caller: u32, owner: Option<u32>) -> Option<PathBuf> {
            to_hand_over_to(Some(&self.definition), &self.paths, this, caller, owner).unwrap()
        }
    }

    /// The paths of someone whose home is `dir`, with their data in the folder `data` of it.
    fn paths_in(dir: &Path, data: &str) -> Paths {
        let (home, data) = (dir.display().to_string(), dir.join(data).display().to_string());
        resolve(|name| match name {
            HOME_VAR => Some(home.clone()),
            ENV_HOME => Some(data.clone()),
            _ => None,
        })
        .unwrap()
    }

    fn service_of(paths: &Paths) -> Service {
        Service {
            user: "agent".to_owned(),
            program: paths.service_current().join("roundhoused"),
            working_dir: paths.data_dir.clone(),
            log: paths.log.clone(),
            environment: vec![(ENV_HOME, paths.data_dir.display().to_string())],
        }
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-typed-by-the-user-the-hub-runs-as-is-run-by-the-release-the-hub-is-on"
    )]
    #[test]
    fn the_hub_s_user_is_handed_to_the_build_their_service_is_on() {
        let machine = Machine::new();

        let handed = machine.handed(&machine.installed_with(), CALLER, Some(CALLER));

        assert_eq!(handed, Some(machine.placed()));
    }

    /// Or it would run itself again without end.
    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-typed-by-the-user-the-hub-runs-as-is-run-by-the-release-the-hub-is-on"
    )]
    #[test]
    fn the_build_handed_to_runs_the_command_itself_however_its_path_is_spelled() {
        let machine = Machine::new();
        let through_the_link = machine.paths.service_current().join(cli_file());
        let by_its_directory = machine.paths.service_builds_dir().join("0.1.9-7").join(cli_file());

        for this in [through_the_link, by_its_directory, machine.placed()] {
            assert_eq!(machine.handed(&this, CALLER, Some(CALLER)), None, "{}", this.display());
        }
    }

    #[spec_link::spec(
        "updates/typing-roundhouse.md",
        "a-command-typed-by-the-user-the-hub-runs-as-is-run-by-the-release-the-hub-is-on"
    )]
    #[test]
    fn root_and_a_data_directory_s_guest_run_this_build() {
        let machine = Machine::new();
        let this = machine.installed_with();

        assert_eq!(machine.handed(&this, 0, Some(0)), None, "root, in root's data directory");
        assert_eq!(machine.handed(&this, 0, Some(CALLER)), None, "root, under sudo");
        assert_eq!(machine.handed(&this, CALLER, Some(502)), None, "in another user's data directory");
        assert_eq!(machine.handed(&this, CALLER, None), None, "with no data directory");
    }

    #[test]
    fn a_hub_no_service_runs_has_no_build_to_hand_over_to() {
        let machine = Machine::new();
        let this = machine.installed_with();
        let handed = |definition: Option<&Definition>, paths: &Paths| {
            to_hand_over_to(definition, paths, &this, CALLER, Some(CALLER)).unwrap()
        };

        assert_eq!(handed(None, &machine.paths), None, "no service on the machine");
        let anothers = paths_in(machine.dir.path(), "another");
        std::fs::write(&machine.definition.path, launchd::launch_daemon(&service_of(&anothers))).unwrap();
        assert_eq!(handed(Some(&machine.definition), &machine.paths), None, "a service for another data directory");
    }

    #[test]
    fn a_service_with_no_build_placed_leaves_the_command_to_this_build() {
        let machine = Machine::new();
        let this = machine.installed_with();
        std::fs::remove_file(machine.paths.service_current()).unwrap();

        assert_eq!(machine.handed(&this, CALLER, Some(CALLER)), None);
    }
}

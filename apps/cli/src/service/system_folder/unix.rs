use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use protocol::StampedBuild;
use protocol::paths::{DaemonFiles, LauncherFiles, cli_file};

use crate::service::placing::place_folder;

/// The link beside the builds to the one the command is of.
const CURRENT: &str = "current";

pub(in crate::service) struct SystemFolder {
    /// Each build has a directory here beside `current`, as a service's builds have in its data directory.
    builds: PathBuf,
    /// A link to the `roundhouse` of `current`.
    command: PathBuf,
}

/// A build's copy in the system folder, which the command isn't of yet.
pub(in crate::service) struct Staged {
    dir: PathBuf,
    /// Only a copy this run made is this run's to remove.
    made: bool,
}

/// Has everything this process makes from here on be for every user to read, whatever umask the administrator's shell
/// has: the copy in the system folder, the command, and the service's definition, which every client reads to tell
/// whose hub the service runs. On a Mac that goes for a link too, which nobody reads whom its mode keeps out.
pub(in crate::service) fn make_for_everyone() {
    // SAFETY: umask sets this process's mask and can't fail.
    unsafe { libc::umask(0o022) };
}

impl SystemFolder {
    /// `/usr/local` is where an administrator puts what no package owns, and its `bin` is on the PATH a Mac and Ubuntu
    /// give every user, and on the one Ubuntu's `sudo` gives.
    #[expect(clippy::unnecessary_wraps, reason = "it takes the place of Windows's, which has none")]
    pub(in crate::service) fn of_this_machine() -> Option<Self> {
        Some(Self { builds: "/usr/local/lib/roundhouse".into(), command: "/usr/local/bin/roundhouse".into() })
    }

    /// Copies the build that `cli` and `daemon` are of into the folder, whole, and leaves the command as it was. The
    /// hub's user then runs the build from here, wherever it was unpacked, so it's made for everyone to read, as
    /// [`make_for_everyone`] has it. One that's here already stays: it's this build, as when this runs from the
    /// command on the PATH.
    pub(in crate::service) fn stage(
        &self,
        build: &StampedBuild,
        daemon: &DaemonFiles,
        cli: &Path,
    ) -> anyhow::Result<Staged> {
        self.check_command()?;
        let dir = self.builds.join(build.dir_name());
        if dir.is_dir() {
            return Ok(Staged { dir, made: false });
        }
        std::fs::create_dir_all(&self.builds).with_context(|| format!("making {}", self.builds.display()))?;
        // Renamed into place once it's whole, so a build's directory here never holds part of one.
        let partial = self.builds.join(format!(".{}.{}", build.dir_name(), std::process::id()));
        // What a process that had this one's ID left, killed while it copied.
        let _ = std::fs::remove_dir_all(&partial);
        copy_build(daemon, cli, &partial).with_context(|| format!("copying this build to {}", partial.display()))?;
        std::fs::rename(&partial, &dir)
            .with_context(|| format!("moving {} to {}", partial.display(), dir.display()))?;
        Ok(Staged { dir, made: true })
    }

    /// Makes the staged build the one the command is of, and removes the builds it was of before. Returns where the
    /// command is.
    pub(in crate::service) fn publish(&self, staged: &Staged) -> anyhow::Result<&Path> {
        let name = staged.dir.file_name().context("naming the build")?;
        let current = self.builds.join(CURRENT);
        relink(Path::new(name), &current)?;
        if let Some(bin) = self.command.parent() {
            std::fs::create_dir_all(bin).with_context(|| format!("making {}", bin.display()))?;
        }
        relink(&current.join(cli_file()), &self.command)?;
        self.remove_all_but(name)?;
        Ok(&self.command)
    }

    /// The program launchd starts a Mac's hub through, copied here the first time from what `shipped` holds. One that's
    /// here already stays, since every release ships the same one, and it's likely running. `None` where none ships.
    pub(in crate::service) fn launcher(&self, shipped: &DaemonFiles) -> anyhow::Result<Option<PathBuf>> {
        let Some(shipped) = shipped.launcher().filter(|launcher| launcher.program().is_file()) else {
            return Ok(None);
        };
        let kept = LauncherFiles::in_dir(&self.builds);
        if !kept.program().is_file() {
            place_folder(shipped.whole(), kept.whole())?;
        }
        Ok(Some(kept.program()))
    }

    /// Removes what staging made, for an install refused before anything else changed.
    pub(in crate::service) fn discard(&self, staged: &Staged) {
        if staged.made {
            let _ = std::fs::remove_dir_all(&staged.dir);
            // Only if it's empty, as it is where this run made it.
            let _ = std::fs::remove_dir(&self.builds);
        }
    }

    /// Removes the command, where it's a link into this folder, and the folder. Says whether either was there.
    pub(in crate::service) fn remove(&self) -> anyhow::Result<bool> {
        let ours = std::fs::read_link(&self.command).is_ok_and(|target| target.starts_with(&self.builds));
        if ours {
            std::fs::remove_file(&self.command).with_context(|| format!("removing {}", self.command.display()))?;
        }
        match std::fs::remove_dir_all(&self.builds) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ours),
            Err(e) => Err(e).with_context(|| format!("removing {}", self.builds.display())),
        }
    }

    /// Before anything changes. A link there is replaced, as the one an earlier install made is. Anything else is
    /// someone's own program by that name, which stays.
    fn check_command(&self) -> anyhow::Result<()> {
        match std::fs::symlink_metadata(&self.command) {
            Ok(found) if found.is_symlink() => Ok(()),
            Ok(_) => anyhow::bail!(
                "{} is there already and isn't a link, so it isn't replaced. Move it away, and run this again",
                self.command.display()
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("reading {}", self.command.display())),
        }
    }

    /// Older builds, and what a copy cut short left. The launcher stays.
    fn remove_all_but(&self, kept: &OsStr) -> anyhow::Result<()> {
        let reading = || format!("reading {}", self.builds.display());
        let launcher = LauncherFiles::in_dir(&self.builds);
        for entry in std::fs::read_dir(&self.builds).with_context(reading)? {
            let entry = entry.with_context(reading)?;
            let path = entry.path();
            if entry.file_name() == kept || entry.file_name() == CURRENT || path == launcher.whole() {
                continue;
            }
            let removed = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            removed.with_context(|| format!("removing {}", path.display()))?;
        }
        Ok(())
    }
}

impl Staged {
    pub(in crate::service) fn cli(&self) -> PathBuf {
        self.dir.join(cli_file())
    }
}

/// As a release's archive unpacks, which is how `hub place` finds the daemon beside the `roundhouse` it's run from.
fn copy_build(daemon: &DaemonFiles, cli: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir(to)?;
    let copy = daemon.in_service_build(to);
    match daemon {
        DaemonFiles::Program(file) => {
            process::copy_program(file, copy.whole())?;
            process::copy_program(&daemon.worker(), &copy.worker())?;
        }
        DaemonFiles::Bundle(folder) => process::copy_folder(folder, copy.whole())?,
    }
    process::copy_program(cli, &to.join(cli_file()))
}

fn relink(target: &Path, at: &Path) -> anyhow::Result<()> {
    process::point_link(target, at).with_context(|| format!("pointing {} at {}", at.display(), target.display()))
}

#[cfg(test)]
mod tests {
    use local_hub::Shipped;
    use process::testing::files_under;

    use super::*;
    use crate::service::testing::{names_in, unpacked};

    fn system_in(dir: &Path) -> SystemFolder {
        SystemFolder { builds: dir.join("lib/roundhouse"), command: dir.join("bin/roundhouse") }
    }

    fn build(number: u64) -> StampedBuild {
        StampedBuild::new("0.1.9", number).unwrap()
    }

    #[test]
    fn a_macs_launcher_goes_where_apps_tell_people_to_find_it() {
        let system = SystemFolder::of_this_machine().unwrap();

        assert_eq!(LauncherFiles::in_dir(&system.builds).whole(), Path::new(protocol::paths::MAC_SERVICE_LAUNCHER));
    }

    #[test]
    fn a_staged_build_is_whole_and_the_command_is_of_it_only_once_it_s_published() {
        for shipped in Shipped::EACH {
            let dir = tempfile::tempdir().unwrap();
            let system = system_in(dir.path());
            let (daemon, cli) = unpacked(shipped, dir.path(), "first");

            let staged = system.stage(&build(7), &daemon, &cli).unwrap();

            let copy = daemon.in_service_build(&system.builds.join("0.1.9-7"));
            assert_eq!(std::fs::read_to_string(staged.cli()).unwrap(), "first", "{shipped:?}");
            assert_eq!(std::fs::read_to_string(copy.program()).unwrap(), "first", "{shipped:?}");
            assert_eq!(std::fs::read_to_string(copy.worker()).unwrap(), "first worker", "{shipped:?}");
            assert_eq!(files_under(copy.whole()), files_under(daemon.whole()), "{shipped:?}");
            assert_eq!(names_in(&system.builds), ["0.1.9-7"], "{shipped:?}");
            assert!(!system.command.exists(), "{shipped:?}");

            let command = system.publish(&staged).unwrap();

            assert_eq!(command, system.command, "{shipped:?}");
            assert_eq!(std::fs::read_to_string(command).unwrap(), "first", "{shipped:?}");
            assert_eq!(command.canonicalize().unwrap(), staged.cli().canonicalize().unwrap(), "{shipped:?}");
            assert_eq!(names_in(&system.builds), ["0.1.9-7", "current"], "{shipped:?}");
        }
    }

    #[test]
    fn publishing_a_build_moves_the_command_to_it_and_removes_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "first");
        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();
        std::fs::create_dir(system.builds.join(".0.1.9-8.123")).unwrap();
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "second");

        let staged = system.stage(&build(8), &daemon, &cli).unwrap();
        assert_eq!(std::fs::read_to_string(&system.command).unwrap(), "first", "staged, and not yet the command");
        system.publish(&staged).unwrap();

        assert_eq!(std::fs::read_to_string(&system.command).unwrap(), "second");
        assert_eq!(names_in(&system.builds), ["0.1.9-8", "current"]);
    }

    #[test]
    fn the_launcher_stays_as_it_was_first_placed_while_builds_come_and_go() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let mut placed = Vec::new();
        for (number, which) in [(7, "first"), (8, "second")] {
            let (daemon, cli) = unpacked(Shipped::Bundle, dir.path(), which);
            let shipped = daemon.launcher().unwrap();
            process::testing::install_bundle(&cli, shipped.whole(), &shipped.program()).unwrap();

            system.publish(&system.stage(&build(number), &daemon, &cli).unwrap()).unwrap();
            placed.push(system.launcher(&daemon).unwrap().unwrap());
        }
        let (plain, _) = unpacked(Shipped::Program, dir.path(), "third");

        assert_eq!(placed[0], placed[1]);
        assert_eq!(std::fs::read_to_string(&placed[0]).unwrap(), "first");
        assert_eq!(names_in(&system.builds), ["0.1.9-8", "Roundhouse Hub.app", "current"]);
        assert_eq!(system.launcher(&plain).unwrap(), None);
        assert!(system.remove().unwrap());
        assert!(!system.builds.exists());
    }

    /// As when `hub install` is typed from the command on the PATH, or the same release is downloaded again.
    #[test]
    fn a_build_that_s_in_the_folder_already_stays_and_isn_t_removed_with_a_refused_install() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "first");
        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "again");

        let from_the_path = system.stage(&build(7), &daemon, &system.command.canonicalize().unwrap()).unwrap();
        let downloaded_again = system.stage(&build(7), &daemon, &cli).unwrap();

        assert!(!from_the_path.made && !downloaded_again.made);
        system.discard(&downloaded_again);
        assert_eq!(std::fs::read_to_string(&system.command).unwrap(), "first");
    }

    #[test]
    fn a_refused_install_leaves_the_folder_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "first");

        let staged = system.stage(&build(7), &daemon, &cli).unwrap();
        system.discard(&staged);

        assert!(!system.builds.exists() && !system.command.exists());

        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "second");
        let staged = system.stage(&build(8), &daemon, &cli).unwrap();
        system.discard(&staged);

        assert_eq!(names_in(&system.builds), ["0.1.9-7", "current"]);
        assert_eq!(std::fs::read_to_string(&system.command).unwrap(), "first");
    }

    #[test]
    fn someone_else_s_program_by_the_command_s_name_is_refused_and_a_link_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "first");
        std::fs::create_dir_all(system.command.parent().unwrap()).unwrap();
        std::fs::write(&system.command, "someone's program").unwrap();

        let refused = system.stage(&build(7), &daemon, &cli).err().unwrap().to_string();

        assert!(refused.contains("isn't a link, so it isn't replaced"), "{refused}");
        assert!(!system.builds.exists(), "nothing was copied");
        assert_eq!(std::fs::read_to_string(&system.command).unwrap(), "someone's program");
        std::fs::remove_file(&system.command).unwrap();
        std::os::unix::fs::symlink(&cli, &system.command).unwrap();
        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();
        assert_eq!(
            system.command.canonicalize().unwrap(),
            system.builds.canonicalize().unwrap().join("0.1.9-7/roundhouse")
        );
    }

    #[test]
    fn removing_takes_the_folder_and_the_command_only_where_it_s_a_link_into_it() {
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Program, dir.path(), "first");
        assert!(!system.remove().unwrap(), "nothing was there");
        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();

        assert!(system.remove().unwrap());
        assert!(!system.builds.exists() && std::fs::symlink_metadata(&system.command).is_err());

        system.publish(&system.stage(&build(7), &daemon, &cli).unwrap()).unwrap();
        std::fs::remove_file(&system.command).unwrap();
        std::os::unix::fs::symlink(&cli, &system.command).unwrap();
        assert!(system.remove().unwrap(), "the folder was there");
        assert_eq!(std::fs::read_link(&system.command).unwrap(), cli, "a link someone else made stays");
    }

    /// Under a mask that keeps others out, as an administrator's shell can have, the hub's user couldn't run the copy,
    /// and on a Mac nobody but root could read the links.
    #[test]
    fn what_an_install_makes_is_for_everyone_to_read_once_the_mask_is_set() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let system = system_in(dir.path());
        let (daemon, cli) = unpacked(Shipped::Bundle, dir.path(), "first");
        let mode = |path: &Path| std::fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;

        make_for_everyone();
        let staged = system.stage(&build(7), &daemon, &cli).unwrap();
        system.publish(&staged).unwrap();

        let copy = daemon.in_service_build(&staged.dir);
        for folder in [dir.path().join("lib"), system.builds.clone(), staged.dir.clone(), dir.path().join("bin")] {
            assert_eq!(mode(&folder), 0o755, "{}", folder.display());
        }
        assert_eq!(mode(&staged.cli()), 0o755);
        assert_eq!(mode(&copy.program()), 0o755);
        assert_eq!(mode(&copy.worker()), 0o755);
        for file in files_under(copy.whole()) {
            let file = copy.whole().join(file);
            assert_eq!(mode(&file) & 0o444, 0o444, "{}", file.display());
            let folder = file.parent().unwrap();
            assert_eq!(mode(folder), 0o755, "{}", folder.display());
        }
        // Linux keeps no mode for a link.
        if cfg!(target_os = "macos") {
            assert_eq!(mode(&system.command), 0o755);
            assert_eq!(mode(&system.builds.join(CURRENT)), 0o755);
        }
    }
}

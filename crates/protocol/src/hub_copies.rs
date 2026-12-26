use std::path::{Path, PathBuf};

use crate::StampedBuild;
use crate::paths::{HUB_COPY_NAME, Paths, daemon_file, program_file, worker_file};

/// The hub and its worker travel together, either as siblings or inside one signed bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DaemonFiles {
    Program(PathBuf),
    /// The folder of an app-like bundle, as a Mac can ship the daemon. macOS knows a program in one by the bundle's
    /// identifier rather than by its path, and won't run the program of one that isn't as its signature sealed it, so
    /// the folder stays whole.
    Bundle(PathBuf),
}

/// The folder of the app-like bundle launchd starts a Mac's hub through, as `docs/decisions/launcher-on-a-mac.md` says.
/// It has the hub's filename, since macOS shows an app's display name only where its file has the same one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherFiles(PathBuf);

impl LauncherFiles {
    #[must_use]
    pub fn in_dir(dir: &Path) -> Self {
        Self(dir.join(bundle_name()))
    }

    pub fn whole(&self) -> &Path {
        &self.0
    }

    pub fn program(&self) -> PathBuf {
        self.0.join("Contents/MacOS").join(HUB_COPY_NAME)
    }
}

impl DaemonFiles {
    /// A bundle only if `path` is named as the bundle that holds the daemon is.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let named_as_the_bundle = path.file_name().is_some_and(|name| name == bundle_name().as_str());
        if named_as_the_bundle { Self::Bundle(path) } else { Self::Program(path) }
    }

    /// The daemon that ships beside `client`. Only a Mac ships a bundle, so anywhere else, or where `is_there` finds no
    /// program in one, it's the plain program, there or not.
    pub fn beside(client: &Path, is_there: impl FnOnce(&Path) -> bool) -> Self {
        let bundle = Self::Bundle(client.with_file_name(bundle_name()));
        if cfg!(target_os = "macos") && is_there(&bundle.program()) {
            return bundle;
        }
        Self::Program(client.with_file_name(daemon_file()))
    }

    pub fn bundle_in(dir: &Path) -> Self {
        Self::Bundle(dir.join(bundle_name()))
    }

    /// Resolve from the running hub (after following any service symlink).
    pub fn from_program(program: &Path) -> Self {
        if let Some(folder) = program.ancestors().nth(3) {
            let bundle = Self::at(folder);
            if matches!(bundle, Self::Bundle(_)) && bundle.program() == program {
                return bundle;
            }
        }
        Self::Program(program.to_path_buf())
    }

    pub fn worker(&self) -> PathBuf {
        match self {
            Self::Program(file) => file.with_file_name(worker_file()),
            Self::Bundle(folder) => folder.join("Contents/Helpers/Roundhouse Worker"),
        }
    }

    /// A bundle holds the launcher, so it goes wherever the hub does. `None` for a plain program.
    pub fn launcher(&self) -> Option<LauncherFiles> {
        match self {
            Self::Program(_) => None,
            Self::Bundle(folder) => Some(LauncherFiles::in_dir(&folder.join("Contents/Helpers"))),
        }
    }

    /// A detached worker keeps the same hub executable marked as its parent did. A plain copy
    /// uses the display name, while a service and a checkout use the daemon's filename.
    pub fn hub_for_worker(worker: &Path, exists: impl FnOnce(&Path) -> bool) -> Option<PathBuf> {
        if let Some(folder) = worker.ancestors().nth(3) {
            let bundle = Self::at(folder);
            if matches!(bundle, Self::Bundle(_)) && bundle.worker() == worker {
                return Some(bundle.program());
            }
        }
        if worker.file_name()? != worker_file().as_str() {
            return None;
        }
        let copy = worker.with_file_name(program_file(HUB_COPY_NAME));
        Some(if exists(&copy) { copy } else { worker.with_file_name(daemon_file()) })
    }

    /// What a release for this platform calls the daemon it ships: the bundle on a Mac, and the plain program anywhere
    /// else.
    pub fn shipped_name() -> String {
        if cfg!(target_os = "macos") { bundle_name() } else { daemon_file() }
    }

    pub fn whole(&self) -> &Path {
        match self {
            Self::Program(path) | Self::Bundle(path) => path,
        }
    }

    /// A bundle keeps it where macOS looks for a bundle's program.
    pub fn program(&self) -> PathBuf {
        match self {
            Self::Program(file) => file.clone(),
            Self::Bundle(folder) => folder.join("Contents").join("MacOS").join(HUB_COPY_NAME),
        }
    }
}

fn bundle_name() -> String {
    format!("{HUB_COPY_NAME}.app")
}

impl Paths {
    /// A build's copy of a daemon that's a plain program.
    pub fn hub_copy(&self, build: &StampedBuild) -> PathBuf {
        self.daemons_dir.join(build.dir_name()).join(program_file(HUB_COPY_NAME))
    }

    /// A bundle's copy is the whole bundle, under its own name, in the build's directory.
    pub fn hub_copy_of(&self, build: &StampedBuild, daemon: &DaemonFiles) -> DaemonFiles {
        match daemon {
            DaemonFiles::Program(_) => DaemonFiles::Program(self.hub_copy(build)),
            DaemonFiles::Bundle(_) => DaemonFiles::bundle_in(&self.daemons_dir.join(build.dir_name())),
        }
    }

    /// A link beside the builds' directories to the one of the hub the launcher starts next, which the client that asks
    /// for the hub points there.
    pub fn launched_hub_copy(&self) -> PathBuf {
        self.daemons_dir.join("current")
    }

    /// Where a Windows hub runs from, whichever build it is: a second name for the build's [`Paths::hub_copy`], which
    /// the client that starts the hub links there each time. The firewall gives a program leave to listen by its path,
    /// so the leave given once outlasts every update.
    pub fn fixed_hub(&self) -> PathBuf {
        self.daemons_dir.join(program_file(HUB_COPY_NAME))
    }

    /// Linked to before it's renamed over [`Paths::fixed_hub`]. `n` keeps each of this process's apart.
    pub fn linking_hub(&self, n: u64) -> PathBuf {
        self.daemons_dir.join(format!(
            "{}{}.{n}{}",
            linking_hub_prefix(),
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        ))
    }
}

/// What every name [`Paths::linking_hub`] gives starts with, so such a name is hidden, and never the name of anything
/// else.
pub fn linking_hub_prefix() -> String {
    format!(".{HUB_COPY_NAME}.linking.")
}

/// Each path the program of a build's copy can have, from the build's directory. The daemon's name is what builds from
/// before copies were called `Roundhouse Hub` gave theirs.
pub fn hub_copy_files() -> [PathBuf; 4] {
    [
        DaemonFiles::bundle_in(Path::new("")).program(),
        program_file(HUB_COPY_NAME).into(),
        daemon_file().into(),
        worker_file().into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{ENV_HOME, HOME_VAR, resolve};

    fn paths() -> (Paths, String) {
        let (home, data) = if cfg!(windows) { ("C:/h", "C:/d") } else { ("/h", "/d") };
        let env = |name: &str| match name {
            HOME_VAR => Some(home.to_owned()),
            ENV_HOME => Some(data.to_owned()),
            _ => None,
        };
        (resolve(env).unwrap(), data.to_owned())
    }

    #[test]
    fn a_hub_copy_is_called_roundhouse_hub_in_a_directory_named_for_its_build() {
        let (paths, data) = paths();

        let copy = paths.hub_copy(&StampedBuild::new("abc123", 7).unwrap());

        let file = format!("Roundhouse Hub{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(copy, Path::new(&data).join("daemons/abc123-7").join(file));
    }

    #[test]
    fn the_fixed_hub_is_called_roundhouse_hub_beside_the_builds_directories() {
        let (paths, _) = paths();
        let copy = paths.hub_copy(&StampedBuild::new("abc123", 7).unwrap());

        let fixed = paths.fixed_hub();
        let linking = paths.linking_hub(3);

        assert_eq!(fixed.parent().unwrap(), copy.parent().unwrap().parent().unwrap());
        assert_eq!(fixed.file_name(), copy.file_name());
        assert_eq!(linking.parent(), fixed.parent());
        let name = linking.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(&linking_hub_prefix()), "{name}");
        assert!(!StampedBuild::is_dir_name(name), "{name}");
    }

    #[test]
    fn a_bundle_is_a_folder_with_the_program_inside_and_a_plain_program_is_one_file() {
        let app = Path::new("app");

        let bundle = DaemonFiles::bundle_in(app);
        let plain = DaemonFiles::Program(app.join("roundhoused"));

        assert_eq!(bundle.whole(), app.join("Roundhouse Hub.app"));
        assert_eq!(bundle.program(), app.join("Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub"));
        assert_eq!(plain.whole(), plain.program());
        assert_eq!(bundle.worker(), app.join("Roundhouse Hub.app/Contents/Helpers/Roundhouse Worker"));
        assert_eq!(plain.worker(), app.join(worker_file()));
        let launcher = "Roundhouse Hub.app/Contents/Helpers/Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub";
        let launcher = app.join(launcher);
        assert_eq!(bundle.launcher().map(|files| files.program()), Some(launcher));
        assert_eq!(plain.launcher(), None);
        for shipped in [
            bundle,
            DaemonFiles::Program(app.join(daemon_file())),
            DaemonFiles::Program(app.join(program_file(HUB_COPY_NAME))),
        ] {
            assert_eq!(DaemonFiles::from_program(&shipped.program()), shipped);
            assert_eq!(
                DaemonFiles::hub_for_worker(&shipped.worker(), |file| file == shipped.program()),
                Some(shipped.program())
            );
        }
    }

    #[test]
    fn only_a_path_named_as_the_bundle_is_one() {
        let bundle = DaemonFiles::bundle_in(Path::new("app"));

        assert_eq!(DaemonFiles::at(bundle.whole()), bundle);
        for plain in ["app/roundhoused", "app/Roundhouse Hub", "app/Another.app", "Roundhouse Hub.app/roundhoused"] {
            assert_eq!(DaemonFiles::at(plain), DaemonFiles::Program(plain.into()), "{plain}");
        }
    }

    #[test]
    fn the_daemon_beside_a_client_is_the_bundle_only_on_a_mac_that_has_one() {
        let client = Path::new("app").join("roundhouse");
        let plain = DaemonFiles::Program(Path::new("app").join(daemon_file()));
        let bundle = DaemonFiles::bundle_in(Path::new("app"));

        let with_a_bundle = DaemonFiles::beside(&client, |program| program == bundle.program());
        let without = DaemonFiles::beside(&client, |_| false);

        assert_eq!(with_a_bundle, if cfg!(target_os = "macos") { bundle.clone() } else { plain.clone() });
        assert_eq!(without, plain);
        assert_eq!(with_a_bundle.whole().file_name().unwrap(), DaemonFiles::shipped_name().as_str());
    }

    /// So what removes a build's copy looks for its program where the copy was put.
    #[test]
    fn each_copy_s_program_is_among_those_a_build_s_directory_can_have() {
        let (paths, data) = paths();
        let build = StampedBuild::new("abc123", 7).unwrap();
        let build_dir = Path::new(&data).join("daemons/abc123-7");

        let bundle = paths.hub_copy_of(&build, &DaemonFiles::bundle_in(Path::new("app")));
        let plain = paths.hub_copy_of(&build, &DaemonFiles::Program("app/roundhoused".into()));

        assert_eq!(bundle, DaemonFiles::bundle_in(&build_dir));
        assert_eq!(plain, DaemonFiles::Program(paths.hub_copy(&build)));
        let programs = hub_copy_files().map(|program| build_dir.join(program));
        assert_eq!(programs, [bundle.program(), plain.program(), build_dir.join(daemon_file()), plain.worker()]);
    }

    #[test]
    fn a_hub_copy_s_directory_is_told_from_any_other_name() {
        let (paths, _) = paths();
        let copy = paths.hub_copy(&StampedBuild::new("0.1.371", 1_794_519_400).unwrap());
        let dir = copy.parent().unwrap().file_name().unwrap().to_str().unwrap();

        assert!(StampedBuild::is_dir_name(dir));
        for other in ["current", "notes", "abc123-new", "-7", "abc123-07", "abc123-+7"] {
            assert!(!StampedBuild::is_dir_name(other), "{other}");
        }
    }
}

//! A service's builds each have a directory beside `current`, a link to the one it runs. The service starts the daemon
//! through the link, so a new build takes over at the hub's next start, and a running worker's binary is never replaced
//! under it.

use std::path::{Path, PathBuf};

use crate::StampedBuild;
use crate::hub_copies::DaemonFiles;
use crate::paths::{Paths, daemon_file, program_file, worker_file};

/// Where an update unpacks the next build. No build is named this, and it goes once the update is done, or as the next
/// hub starts after one cut short.
pub const SERVICE_UPDATE_DIR: &str = ".update";

pub fn cli_file() -> String {
    program_file("roundhouse")
}

/// Each path a program of a service's build can have, from the build's directory. The daemon's come first, since
/// processes run from the daemon, and its build's command line stays for as long as they do.
pub fn service_programs() -> [PathBuf; 4] {
    [DaemonFiles::bundle_in(Path::new("")).program(), daemon_file().into(), worker_file().into(), cli_file().into()]
}

impl DaemonFiles {
    /// Where a service's build keeps a daemon that ships as this one does, with `dir` the build's directory, or the
    /// service's link to it.
    #[must_use]
    pub fn in_service_build(&self, dir: &Path) -> Self {
        match self {
            Self::Program(_) => Self::Program(dir.join(daemon_file())),
            Self::Bundle(_) => Self::bundle_in(dir),
        }
    }
}

impl Paths {
    pub fn service_builds_dir(&self) -> PathBuf {
        self.data_dir.join("service")
    }

    pub fn service_build(&self, build: &StampedBuild) -> PathBuf {
        self.service_builds_dir().join(build.dir_name())
    }

    /// The link names the build's directory from beside it.
    pub fn service_current(&self) -> PathBuf {
        self.service_builds_dir().join("current")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{ENV_HOME, HOME_VAR, resolve};

    fn paths() -> (Paths, &'static str) {
        let (home, data) = if cfg!(windows) { ("C:/h", "C:/d") } else { ("/h", "/d") };
        let env = |name: &str| match name {
            HOME_VAR => Some(home.to_owned()),
            ENV_HOME => Some(data.to_owned()),
            _ => None,
        };
        (resolve(env).unwrap(), data)
    }

    #[test]
    fn each_build_of_a_service_has_a_directory_beside_the_link_to_the_one_it_runs() {
        let (paths, data) = paths();

        let build = paths.service_build(&StampedBuild::new("0.1.371", 1_794_519_400).unwrap());
        let current = paths.service_current();

        assert_eq!(build, Path::new(data).join("service/0.1.371-1794519400"));
        assert_eq!(build.parent(), current.parent());
    }

    /// So what removes a build looks for its daemon where placing the build put it.
    #[test]
    fn a_service_s_build_keeps_the_daemon_as_it_ships_among_the_programs_a_build_can_have() {
        let (paths, _) = paths();
        let build = paths.service_build(&StampedBuild::new("0.1.371", 7).unwrap());
        let unpacked = Path::new("unpacked");

        let bundle = DaemonFiles::bundle_in(unpacked).in_service_build(&build);
        let plain = DaemonFiles::Program(unpacked.join("roundhoused")).in_service_build(&build);

        assert_eq!(bundle, DaemonFiles::bundle_in(&build));
        assert_eq!(plain, DaemonFiles::Program(build.join(daemon_file())));
        let programs = service_programs().map(|program| build.join(program));
        assert_eq!(programs, [bundle.program(), plain.program(), plain.worker(), build.join(cli_file())]);
    }
}

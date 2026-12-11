use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::error::Error;

const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Git would take these over the folder it's run in.
const WHERE: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Settings {
    /// None of the person's git config, in the tool's own repositories, since any could change what git does there,
    /// such as merging only by fast-forward or running a hook.
    Isolated,
    /// For reaching upstream, which the person says how to reach, and for reading this repository, whose ignore files
    /// are theirs.
    Persons,
}

#[derive(Clone, Debug)]
pub struct Git {
    environment: BTreeMap<OsString, OsString>,
}

impl Git {
    pub fn new(environment: impl IntoIterator<Item = (OsString, OsString)>) -> Self {
        Self { environment: environment.into_iter().collect() }
    }

    pub(crate) fn run<A: AsRef<OsStr>>(
        &self,
        settings: Settings,
        dir: &Path,
        args: impl IntoIterator<Item = A>,
    ) -> Result<String, Error> {
        let args: Vec<OsString> = args.into_iter().map(|arg| arg.as_ref().to_os_string()).collect();
        let output = self.output(settings, dir, &args, None)?;
        if !output.status.success() {
            return Err(Error::Git {
                command: args.iter().map(|arg| arg.to_string_lossy()).collect::<Vec<_>>().join(" "),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Whether it failed or not.
    pub(crate) fn output(
        &self,
        settings: Settings,
        dir: &Path,
        args: &[OsString],
        input: Option<File>,
    ) -> Result<Output, Error> {
        let mut command = Command::new("git");
        command.current_dir(dir).env_clear().envs(self.environment.iter().filter(|(name, _)| {
            let name = name.to_string_lossy();
            match settings {
                Settings::Isolated => !name.starts_with("GIT_"),
                Settings::Persons => !WHERE.contains(&name.as_ref()),
            }
        }));
        if settings == Settings::Isolated {
            command.env("GIT_CONFIG_GLOBAL", NOTHING).env("GIT_CONFIG_NOSYSTEM", "1");
            // Git reads each from a default place, such as ~/.config/git, whatever the settings say.
            command.arg("-c").arg(format!("core.attributesFile={NOTHING}"));
            command.arg("-c").arg(format!("core.excludesFile={NOTHING}"));
            // A copy is thousands of loose objects, past which a commit starts `git gc` in the background, which
            // packs and prunes them, and packs the refs, while the next command reads them.
            command.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"]);
        } else {
            // Tests in a container run as root over a mounted checkout owned by another user.
            command.args(["-c", "safe.directory=*"]);
        }
        command.args(["-c", "user.name=third-party-sync", "-c", "user.email=third-party-sync@localhost"]).args(args);
        command.stdin(input.map_or_else(Stdio::null, Stdio::from));
        command.output().map_err(Error::NoGit)
    }
}

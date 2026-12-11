use std::path::{Path, PathBuf};
use std::process::Command;

use protocol::paths;

pub(crate) struct ServiceUser {
    pub(crate) name: String,
    ids: Ids,
    pub(crate) home: PathBuf,
    pub(crate) shell: Option<String>,
}

#[cfg(unix)]
struct Ids {
    uid: u32,
    gid: u32,
}

#[cfg(windows)]
enum Ids {}

impl ServiceUser {
    /// `program` as this user runs it: as them, in their home, with that as its home and this process's `PATH`, and
    /// with nothing else of the administrator's environment. So it finds the user's files where their own commands
    /// look, and what it makes is theirs.
    pub(crate) fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command.env_clear().env(paths::HOME_VAR, &self.home).current_dir(&self.home);
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        self.runs(&mut command);
        command
    }
}

#[cfg(unix)]
impl ServiceUser {
    pub(crate) fn named(name: &str) -> anyhow::Result<Self> {
        let found = process::OsUser::named(name)?;
        let user = found.ok_or_else(|| anyhow::anyhow!("this machine has no user called {name}"))?;
        let home = user.home.ok_or_else(|| anyhow::anyhow!("{name} has no home directory"))?;
        let ids = Ids { uid: user.uid, gid: user.gid };
        Ok(Self { name: name.to_owned(), ids, home, shell: user.shell })
    }

    fn runs(&self, command: &mut Command) {
        use std::os::unix::process::CommandExt as _;

        // `Command` forks to switch user, since `posix_spawn` can't. That's safe only while the installer has no thread
        // but its main one, as `docs/reference/starting-processes.md` says.
        command.uid(self.ids.uid).gid(self.ids.gid);
    }
}

/// The test's own process may run a program as this one without being an administrator.
#[cfg(all(test, unix))]
impl ServiceUser {
    pub(crate) fn of_this_test(home: &Path) -> Self {
        // SAFETY: getuid and getgid take nothing and can't fail.
        let ids = unsafe { Ids { uid: libc::getuid(), gid: libc::getgid() } };
        Self { name: "someone".to_owned(), ids, home: home.to_path_buf(), shell: None }
    }
}

#[cfg(windows)]
impl ServiceUser {
    pub(crate) fn named(_name: &str) -> anyhow::Result<Self> {
        anyhow::bail!(super::installing::NOT_ON_WINDOWS)
    }

    fn runs(&self, _command: &mut Command) {
        match self.ids {}
    }
}

#[cfg(unix)]
pub(crate) fn is_administrator() -> bool {
    crate::whose_hub::caller_id() == 0
}

#[cfg(windows)]
pub(crate) fn is_administrator() -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use super::*;

    const PRINTER: &str = env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer");

    /// The test's own environment holds what Cargo gives every test. It stands for the administrator's environment.
    #[test]
    fn what_a_user_runs_gets_their_home_and_this_process_s_path_and_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let user = ServiceUser::of_this_test(home.path());
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());

        let mut command = user.command(Path::new(PRINTER));
        let output = command.arg(process::PRINTS_ENVIRONMENT).output().unwrap();

        let mut given = process::printed_environment(&output.stdout).unwrap();
        given.sort();
        let home_is = home.path().display().to_string();
        let path = std::env::var("PATH").unwrap();
        assert_eq!(given, [(paths::HOME_VAR.to_owned(), home_is), ("PATH".to_owned(), path)]);
        assert_eq!(command.get_current_dir(), Some(home.path()));
    }
}

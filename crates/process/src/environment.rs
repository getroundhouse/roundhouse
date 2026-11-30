use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;

/// What a process is given beyond the environment it inherits: variables set, and variables taken out. It goes on a
/// command last, just before it starts, so nothing set on the command before can undo it. A `tokio` command takes it
/// through `as_std_mut`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    set: Vec<(OsString, OsString)>,
    taken_out: Vec<OsString>,
    /// Whether a process keeps nothing of what it inherits, but what its command was told to set, as a test gives the
    /// code under it, through [`crate::testing::WholeEnvironment::given`]. The product always adds to what it inherits. A test can't clear
    /// its own environment instead, since every test in its process shares it, nor wrap each program the code starts,
    /// such as git, without changing what's tested.
    #[cfg(any(test, feature = "testing"))]
    inherits_nothing: bool,
}

impl Environment {
    /// Nothing beyond what a process inherits.
    pub const NONE: Self = Self {
        set: Vec::new(),
        taken_out: Vec::new(),
        #[cfg(any(test, feature = "testing"))]
        inherits_nothing: false,
    };

    /// Nothing of what a process inherits, but what its command was told to set, such as a setting of the code that
    /// starts it, which stays as the code set it.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) const INHERITING_NOTHING: Self = Self { set: Vec::new(), taken_out: Vec::new(), inherits_nothing: true };

    /// Gives `name` as `value`.
    #[must_use]
    pub fn with(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.set.push((name.into(), value.into()));
        self
    }

    /// Takes `name` out of what a process inherits, and out of what this gave it before, so the process has none of
    /// it. Giving it after gives it again.
    #[must_use]
    pub fn without(mut self, name: impl Into<OsString>) -> Self {
        let name = name.into();
        self.set.retain(|(given, _)| *given != name);
        self.taken_out.push(name);
        self
    }

    /// Puts it on `command`.
    pub fn apply(&self, command: &mut impl TakesEnvironment) {
        #[cfg(any(test, feature = "testing"))]
        if self.inherits_nothing {
            command.inherit_nothing();
        }
        for name in &self.taken_out {
            command.take_out(name);
        }
        for (name, value) in &self.set {
            command.give(name, value);
        }
    }

    /// Resolves a bare program name on the `PATH` this environment gives the child, or returns `program` unchanged if
    /// it already has a path separator, isn't found, or isn't on Unix.
    ///
    /// On macOS, spawning a bare program name with an explicit `PATH` makes Rust fall back from `posix_spawn` to
    /// `fork`/`exec`, where `libSystem_atfork_child` can abort a child pre-exec in a multithreaded process. Giving
    /// `Command::new` the resolved path keeps it on `posix_spawn`.
    pub fn resolve(&self, program: impl AsRef<OsStr>) -> PathBuf {
        #[cfg(unix)]
        {
            resolve_on_path(program.as_ref(), self.unix_path().as_deref())
        }
        #[cfg(not(unix))]
        {
            PathBuf::from(program.as_ref())
        }
    }

    #[cfg(unix)]
    fn unix_path(&self) -> Option<OsString> {
        let name = OsStr::new("PATH");
        if let Some((_, value)) = self.set.iter().rfind(|(k, _)| k == name) {
            return Some(value.clone());
        }
        #[cfg(any(test, feature = "testing"))]
        if self.inherits_nothing {
            return None;
        }
        if self.taken_out.iter().any(|k| k == name) {
            return None;
        }
        std::env::var_os(name)
    }
}

/// Resolves a bare program name against absolute directories in `path` on Unix so `Command::spawn` can use
/// `posix_spawn` instead of falling back to `fork`/`exec` when `PATH` is set on the command.
#[cfg(any(test, feature = "testing", unix))]
pub(crate) fn resolve_on_path(program: &OsStr, path: Option<&OsStr>) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let bytes = program.as_encoded_bytes();
        if bytes.is_empty() || bytes.contains(&b'/') {
            return PathBuf::from(program);
        }
        if let Some(path) = path {
            for dir in std::env::split_paths(path) {
                if !dir.is_absolute() {
                    continue;
                }
                let candidate = dir.join(program);
                if std::fs::metadata(&candidate)
                    .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
                {
                    return candidate;
                }
            }
        }
        PathBuf::from(program)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        PathBuf::from(program)
    }
}

/// A command an [`Environment`] goes on, which starts its process with what it inherits and these changes to it: a
/// standard library's, or another, such as the one a PTY's program is started with.
pub trait TakesEnvironment {
    fn take_out(&mut self, name: &OsStr);
    fn give(&mut self, name: &OsStr, value: &OsStr);

    /// Takes out everything the process would inherit, but what the command was told to set. Only a test asks it, to
    /// give the code under it a whole environment of its own, through `testing::WholeEnvironment::given`, which only
    /// the `testing` feature builds. It's a part of the trait in every build, since a crate that implements the trait
    /// can't tell whether another crate in the same build turned that feature on.
    fn inherit_nothing(&mut self);
}

impl TakesEnvironment for Command {
    fn take_out(&mut self, name: &OsStr) {
        self.env_remove(name);
    }

    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.env(name, value);
    }

    /// What it inherits is this process's environment, as it is when it starts.
    fn inherit_nothing(&mut self) {
        let told: Vec<OsString> = self.get_envs().map(|(name, _)| name.to_os_string()).collect();
        let inherited = std::env::vars_os().map(|(name, _)| name).filter(|name| !told.contains(name));
        for name in inherited.collect::<Vec<_>>() {
            self.env_remove(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    /// What `command` changes of what it inherits, by name, with no value for what it takes out.
    fn changes(command: &Command) -> Vec<(&OsStr, Option<&OsStr>)> {
        let mut changes: Vec<_> = command.get_envs().collect();
        changes.sort();
        changes
    }

    #[test]
    fn what_it_gives_and_takes_out_goes_on_last() {
        let mut command = Command::new("git");
        command.env("GH_TOKEN", "the-machines-own").env("KEPT", "kept");
        let environment = Environment::NONE.with("GH_CONFIG_DIR", "/gh").without("GH_TOKEN");

        environment.apply(&mut command);

        let os = OsStr::new;
        let taken_out = None;
        assert_eq!(
            changes(&command),
            [(os("GH_CONFIG_DIR"), Some(os("/gh"))), (os("GH_TOKEN"), taken_out), (os("KEPT"), Some(os("kept")))]
        );
    }

    /// As code that adds to an environment it was handed takes out what that one gave, such as the worker taking git's
    /// repository variables out of the one it was built with.
    #[test]
    fn what_it_takes_out_it_no_longer_gives_until_it_gives_it_again() {
        let environment = Environment::NONE.with("GIT_DIR", "/elsewhere").with("KEPT", "kept").without("GIT_DIR");
        let given_again = environment.clone().with("GIT_DIR", "/here");
        let (mut command, mut again) = (Command::new("git"), Command::new("git"));

        environment.apply(&mut command);
        given_again.apply(&mut again);

        let os = OsStr::new;
        let taken_out = None;
        assert_eq!(changes(&command), [(os("GIT_DIR"), taken_out), (os("KEPT"), Some(os("kept")))]);
        assert_eq!(changes(&again), [(os("GIT_DIR"), Some(os("/here"))), (os("KEPT"), Some(os("kept")))]);
    }

    #[test]
    fn none_leaves_a_command_as_it_was() {
        let mut command = Command::new("git");
        command.env("GH_TOKEN", "the-machines-own");

        Environment::NONE.apply(&mut command);

        assert_eq!(command.get_envs().count(), 1);
        assert_eq!(Environment::NONE, Environment::default());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_finds_an_executable_on_the_environment_path() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let (first, second, third) = (dir.path().join("first"), dir.path().join("second"), dir.path().join("third"));
        std::fs::create_dir_all(first.join("tool")).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::create_dir_all(&third).unwrap();
        std::fs::write(second.join("tool"), "#!/bin/sh\n").unwrap();
        let runnable = third.join("tool");
        std::fs::write(&runnable, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&runnable, std::fs::Permissions::from_mode(0o755)).unwrap();

        let path = std::env::join_paths([&first, &second, &third]).unwrap();
        let environment = Environment::NONE.with("PATH", path);
        assert_eq!(environment.resolve("tool"), runnable);
        assert_eq!(environment.resolve("./tool"), PathBuf::from("./tool"));
        assert_eq!(environment.resolve("missing"), PathBuf::from("missing"));
        assert_eq!(Environment::NONE.without("PATH").resolve("git"), PathBuf::from("git"));
    }
}

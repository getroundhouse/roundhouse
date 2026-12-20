use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;

/// Changes to what a process inherits. It goes on a command last, just before it starts, so nothing set on the command
/// before can undo it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    set: Vec<(OsString, OsString)>,
    taken_out: Vec<OsString>,
    /// Only for [`crate::testing::WholeEnvironment::given`]. A test can't clear its own environment instead, since
    /// every test in its process shares it.
    #[cfg(any(test, feature = "testing"))]
    inherits_nothing: bool,
}

impl Environment {
    #[cfg(any(test, feature = "testing"))]
    pub(crate) const INHERITING_NOTHING: Self = Self { set: Vec::new(), taken_out: Vec::new(), inherits_nothing: true };
    pub const NONE: Self = Self {
        set: Vec::new(),
        taken_out: Vec::new(),
        #[cfg(any(test, feature = "testing"))]
        inherits_nothing: false,
    };

    /// Skip relative entries. An agent must never select an executable from the worktree.
    pub fn find_program(&self, name: &str) -> Option<PathBuf> {
        let path = self.var("PATH")?;
        let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&executable))
            .find(|file| runs(file))
    }

    #[must_use]
    pub fn with(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.set.push((name.into(), value.into()));
        self
    }

    /// Takes `name` out of the environment, undoing an earlier [`with`](Self::with) of it. A later one gives it again.
    #[must_use]
    pub fn without(mut self, name: impl Into<OsString>) -> Self {
        let name = name.into();
        self.set.retain(|(given, _)| *given != name);
        self.taken_out.push(name);
        self
    }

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

    /// `program` on the `PATH` this environment gives the child, or unchanged if it has a path separator, isn't found,
    /// or this isn't Unix. On macOS, a bare name with a `PATH` set on the command makes std spawn with `fork`/`exec`
    /// rather than `posix_spawn`, and the child can abort before `exec` in a multithreaded process.
    pub fn resolve(&self, program: impl AsRef<OsStr>) -> PathBuf {
        #[cfg(unix)]
        {
            resolve_on_path(program.as_ref(), self.var("PATH").as_deref())
        }
        #[cfg(not(unix))]
        {
            PathBuf::from(program.as_ref())
        }
    }

    /// What a process given this environment has for `name`: what this sets, or else what this process has, unless
    /// this takes it out.
    pub fn var(&self, name: impl AsRef<OsStr>) -> Option<OsString> {
        let name = name.as_ref();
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

#[cfg(any(test, feature = "testing", unix))]
pub(crate) fn resolve_on_path(program: &OsStr, path: Option<&OsStr>) -> PathBuf {
    #[cfg(unix)]
    {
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
                if runs(&candidate) {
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

/// A file anyone may run.
#[cfg(unix)]
pub fn runs(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Windows goes by a file's extension, which the names looked for already have.
#[cfg(windows)]
pub fn runs(path: &std::path::Path) -> bool {
    path.is_file()
}

pub trait TakesEnvironment {
    fn take_out(&mut self, name: &OsStr);
    fn give(&mut self, name: &OsStr, value: &OsStr);

    /// Takes out everything the process would inherit, but what the command was told to set. Only a test calls it, but
    /// it's in every build, since a crate implementing the trait can't tell whether another turned on `testing`.
    fn inherit_nothing(&mut self);
}

impl TakesEnvironment for Command {
    fn take_out(&mut self, name: &OsStr) {
        self.env_remove(name);
    }

    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.env(name, value);
    }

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

    fn changes(command: &Command) -> Vec<(&OsStr, Option<&OsStr>)> {
        let mut changes: Vec<_> = command.get_envs().collect();
        changes.sort();
        changes
    }

    #[test]
    fn what_it_gives_and_takes_out_goes_on_last() {
        let mut command = Command::new("git");
        command.env("GH_TOKEN", "the-machines-token").env("KEPT", "kept");
        let environment = Environment::NONE.with("GH_CONFIG_DIR", "/gh").without("GH_TOKEN");

        environment.apply(&mut command);

        let os = OsStr::new;
        let taken_out = None;
        assert_eq!(
            changes(&command),
            [(os("GH_CONFIG_DIR"), Some(os("/gh"))), (os("GH_TOKEN"), taken_out), (os("KEPT"), Some(os("kept")))]
        );
    }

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
    fn a_variable_is_what_it_sets_or_else_what_this_process_has_unless_taken_out() {
        let set = Environment::NONE.with("GIT_CONFIG_COUNT", "1").with("GIT_CONFIG_COUNT", "2");

        assert_eq!(set.var("GIT_CONFIG_COUNT"), Some("2".into()), "the last it sets");
        assert_eq!(Environment::NONE.var("PATH"), std::env::var_os("PATH"));
        assert_eq!(Environment::NONE.without("PATH").var("PATH"), None);
        assert_eq!(Environment::INHERITING_NOTHING.var("PATH"), None);
    }

    #[test]
    fn none_leaves_a_command_as_it_was() {
        let mut command = Command::new("git");
        command.env("GH_TOKEN", "the-machines-token");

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

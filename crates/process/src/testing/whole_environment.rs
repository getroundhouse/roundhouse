use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

use protocol::testing::ENV_TEST_PROCESS;

use crate::Environment;

const KEPT: &[&str] =
    if cfg!(windows) { &["PATH", "PATHEXT", "SYSTEMROOT", "WINDIR", "TEMP", "TMP"] } else { &["PATH", "TMPDIR"] };

/// Windows takes a name in any case as the same, and has some in mixed case, such as `SystemRoot`, so there it's found
/// in any case and kept as [`KEPT`] spells it. A process started without `SystemRoot` can't open a socket.
fn kept_as(name: &OsStr) -> Option<&'static str> {
    KEPT.iter().copied().find(|kept| if cfg!(windows) { name.eq_ignore_ascii_case(kept) } else { name == *kept })
}

const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// A login shell that prints nothing and fails, so a hub runs none of the person's shell setup.
const SAYS_NOTHING: &str = "/usr/bin/false";

/// The whole environment of a process a test starts, unlike an [`Environment`], which is what a process gets beyond
/// what it inherits, so nothing in the environment of whoever runs the tests changes what it does.
#[derive(Clone, Debug)]
pub struct WholeEnvironment {
    vars: BTreeMap<OsString, OsString>,
}

impl WholeEnvironment {
    /// `home` needn't exist. This process is the test, so a hub started in it stops once the test has gone.
    pub fn for_a_test(home: &Path) -> Self {
        let mut environment = Self::kept();
        environment.set(HOME, home).set("SHELL", SAYS_NOTHING).set(ENV_TEST_PROCESS, std::process::id().to_string());
        environment
    }

    pub(super) fn kept() -> Self {
        let vars = std::env::vars_os().filter_map(|(name, value)| Some((OsString::from(kept_as(&name)?), value)));
        Self { vars: vars.collect() }
    }

    pub fn set(&mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> &mut Self {
        self.vars.insert(name.into(), value.into());
        self
    }

    pub fn remove(&mut self, name: impl AsRef<OsStr>) -> &mut Self {
        self.vars.remove(name.as_ref());
        self
    }

    pub fn put_first_on_path(&mut self, dir: &Path) -> &mut Self {
        let path = self.vars.get(OsStr::new("PATH")).map(std::env::split_paths).into_iter().flatten();
        let joined = std::env::join_paths(std::iter::once(dir.to_path_buf()).chain(path))
            .unwrap_or_else(|e| panic!("{} can't go in a PATH: {e}", dir.display()));
        self.set("PATH", joined)
    }

    pub fn get(&self, name: impl AsRef<OsStr>) -> Option<&OsStr> {
        self.vars.get(name.as_ref()).map(OsString::as_os_str)
    }

    pub fn vars(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.vars.iter().map(|(name, value)| (name.as_os_str(), value.as_os_str()))
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(crate::environment::resolve_on_path(program.as_ref(), self.get("PATH")));
        command.env_clear().envs(&self.vars);
        command
    }

    /// This environment as an [`Environment`], for code under test that takes one. What the code set on the command
    /// before applying this stays, unless this sets it too.
    pub fn given(&self) -> Environment {
        self.vars().fold(Environment::INHERITING_NOTHING, |given, (name, value)| given.with(name, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_s_environment_keeps_only_what_finds_programs_and_temporary_files_and_names_the_test() {
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some(), "Cargo sets it for a test");
        let home = Path::new("nowhere");

        let environment = WholeEnvironment::for_a_test(home);

        let names: Vec<&OsStr> = environment.vars().map(|(name, _)| name).collect();
        let given = [HOME, "SHELL", ENV_TEST_PROCESS];
        assert!(names.iter().all(|name| KEPT.iter().chain(&given).any(|kept| name == kept)), "{names:?}");
        assert_eq!(environment.get("PATH"), std::env::var_os("PATH").as_deref());
        assert_eq!(environment.get("SYSTEMROOT"), std::env::var_os("SYSTEMROOT").as_deref());
        assert_eq!(environment.get(HOME), Some(home.as_os_str()));
        assert_eq!(environment.get("SHELL"), Some(OsStr::new(SAYS_NOTHING)));
        assert_eq!(environment.get(ENV_TEST_PROCESS), Some(OsStr::new(&std::process::id().to_string())));
    }

    #[test]
    fn a_directory_put_first_on_the_path_comes_before_the_rest() {
        let mut environment = WholeEnvironment::kept();
        environment.set("PATH", std::env::join_paths(["one", "two"]).unwrap());

        environment.put_first_on_path(Path::new("stand-ins"));

        let path: Vec<_> = std::env::split_paths(environment.get("PATH").unwrap()).collect();
        assert_eq!(path, [Path::new("stand-ins"), Path::new("one"), Path::new("two")]);
    }

    /// What macOS gives every process, even one started with nothing.
    #[cfg(unix)]
    const THE_SYSTEM_GIVES: &str = "__CF_USER_TEXT_ENCODING";

    #[cfg(unix)]
    fn names_printed(env: &mut Command) -> Vec<String> {
        let printed = String::from_utf8(env.output().unwrap().stdout).unwrap();
        let names = printed.lines().filter_map(|line| line.split_once('=')).map(|(name, _)| name.to_string());
        let mut names: Vec<String> = names.filter(|name| name != THE_SYSTEM_GIVES).collect();
        names.sort_unstable();
        names
    }

    #[cfg(unix)]
    fn kept_and(also: &[&str]) -> Vec<String> {
        let kept = KEPT.iter().copied().filter(|name| std::env::var_os(name).is_some());
        let mut expected: Vec<String> = kept.chain(also.iter().copied()).map(str::to_string).collect();
        expected.sort_unstable();
        expected
    }

    #[cfg(unix)]
    #[test]
    fn a_process_started_in_it_has_nothing_else() {
        let mut environment = WholeEnvironment::kept();
        environment.set("ONLY", "this");

        let names = names_printed(&mut environment.command("env"));

        assert_eq!(names, kept_and(&["ONLY"]));
    }

    /// The command sets `CARGO_PKG_NAME`, which this process has too, as code under test sets a script's variables.
    #[cfg(unix)]
    #[test]
    fn a_process_given_it_has_nothing_else_but_what_its_command_was_told() {
        let has = |name| std::env::var_os(name).is_some();
        assert!(has("CARGO_MANIFEST_DIR") && has("CARGO_PKG_NAME"), "Cargo sets them for a test");
        let mut environment = WholeEnvironment::kept();
        environment.set("ONLY", "this");
        let mut env = Command::new("env");
        env.env("CARGO_PKG_NAME", "told");

        environment.given().apply(&mut env);

        assert_eq!(names_printed(&mut env), kept_and(&["CARGO_PKG_NAME", "ONLY"]));
    }
}

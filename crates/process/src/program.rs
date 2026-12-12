use std::ffi::OsString;
use std::path::PathBuf;

/// A program and the arguments it's always started with, before any that one use of it adds, such as the daemon's
/// binary in one of its hidden modes, or a stand-in for it in a test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub args: Vec<OsString>,
}

impl Program {
    pub fn new(path: impl Into<PathBuf>, args: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        Self { path: path.into(), args: args.into_iter().map(Into::into).collect() }
    }

    /// Starts it with its arguments, to which the caller adds any others.
    pub fn command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(&self.path);
        command.args(&self.args);
        command
    }

    /// Its path, then its arguments, as a program given another to run takes it, such as git takes a credential helper.
    pub fn words(&self) -> Vec<OsString> {
        std::iter::once(self.path.clone().into_os_string()).chain(self.args.iter().cloned()).collect()
    }
}

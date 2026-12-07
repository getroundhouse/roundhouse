use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::process::Child;

use portable_pty::PtyPair;
use process::{Environment, OnPty, TakesEnvironment as _};
use protocol::terminal::TerminalExit;

use super::super::command::environment;

/// The user's login shell, so it reads their profile. `starter`, the daemon, puts it on the PTY, so the worker doesn't
/// fork, as [`OnPty`] says.
pub(in crate::terminals::shell) fn start(
    pty: &PtyPair,
    starter: &Path,
    cwd: &str,
    env: &[(String, String)],
    given: &Environment,
) -> io::Result<Started> {
    let secondary =
        pty.master.tty_name().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the PTY has no path"))?;
    let mut shell = OnPty::new(starter, &secondary)?;
    shell.current_dir(Path::new(cwd));
    environment(&mut shell, env, given);
    let program = process::login_shell(shell.var("SHELL").as_deref());
    shell.give(OsStr::new("SHELL"), program.as_os_str());
    shell.spawn(&program, &login_name(&program)).map(Started)
}

/// `-` and its file's name, which has a shell run as a login shell.
fn login_name(program: &Path) -> OsString {
    let mut name = OsString::from("-");
    name.push(program.file_name().unwrap_or(program.as_os_str()));
    name
}

pub(in crate::terminals::shell) struct Started(Child);

impl Started {
    /// The daemon's, which the shell keeps as it takes the daemon's place.
    #[expect(clippy::unnecessary_wraps, reason = "it takes the place of Windows', which may have none")]
    pub(in crate::terminals::shell) fn pid(&self) -> Option<u32> {
        Some(self.0.id())
    }

    /// Blocks until it exits.
    pub(in crate::terminals::shell) fn wait(mut self) -> TerminalExit {
        TerminalExit { code: self.0.wait().ok().and_then(|status| status.code()) }
    }
}

use std::ffi::OsStr;
use std::io;
use std::os::windows::io::BorrowedHandle;
use std::path::Path;

use portable_pty::{Child, CommandBuilder, PtyPair};
use process::{Environment, Job, TakesEnvironment};
use protocol::terminal::TerminalExit;

use super::super::command::environment;

/// `cmd.exe`, or whatever `ComSpec` names. Windows puts it on its pseudoconsole as it creates it, which forks nothing,
/// so it needs no `starter`.
pub(in crate::terminals::shell) fn start(
    pty: &PtyPair,
    _starter: &Path,
    cwd: &str,
    env: &[(String, String)],
    given: &Environment,
) -> io::Result<Started> {
    let mut command = CommandBuilder::new_default_prog();
    command.cwd(cwd);
    environment(&mut Shell(&mut command), env, given);
    let job = Job::new()?;
    let mut child = pty.slave.spawn_command(command).map_err(io::Error::other)?;
    // Portable-pty starts the shell itself. Assign it before the terminal accepts any input.
    let handle = child.as_raw_handle().ok_or_else(|| io::Error::other("missing shell handle"));
    if let Err(error) = handle.and_then(|raw| {
        // SAFETY: The shell retains its process handle through this call.
        job.assign(unsafe { BorrowedHandle::borrow_raw(raw) })
    }) {
        child.kill()?;
        return Err(error);
    }
    Ok(Started { child, job })
}

pub(in crate::terminals::shell) struct Started {
    child: Box<dyn Child + Send + Sync>,
    job: Job,
}

impl Started {
    pub(in crate::terminals::shell) fn pid(&self) -> Option<u32> {
        self.child.process_id()
    }

    /// Blocks until it exits.
    pub(in crate::terminals::shell) fn wait(mut self) -> TerminalExit {
        let status = self.child.wait();
        self.job.finish();
        let code =
            status.ok().filter(|status| status.signal().is_none()).map(|status| status.exit_code().cast_signed());
        TerminalExit { code }
    }
}

/// Wrapped, since neither the trait nor portable-pty's command is this crate's.
struct Shell<'a>(&'a mut CommandBuilder);

impl TakesEnvironment for Shell<'_> {
    fn take_out(&mut self, name: &OsStr) {
        self.0.env_remove(name);
    }

    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.0.env(name, value);
    }

    /// What it inherits is what portable-pty copied of this process's environment as the command was made, and what
    /// it was told is what was set on it since. Portable-pty lists each only by names that are UTF-8.
    fn inherit_nothing(&mut self) {
        let told: Vec<&str> = self.0.iter_extra_env_as_str().map(|(name, _)| name).collect();
        let full = self.0.iter_full_env_as_str().map(|(name, _)| name);
        let inherited: Vec<String> = full.filter(|name| !told.contains(name)).map(str::to_string).collect();
        for name in inherited {
            self.0.env_remove(name);
        }
    }
}

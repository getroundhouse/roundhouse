use std::io;
use std::process::ExitStatus;

use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

use super::Job;

pub struct GroupChild {
    pub(super) child: Child,
    job: Option<Job>,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

impl GroupChild {
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        let status = self.child.wait().await?;
        // A descendant can hold the pipes or the working directory long after the CLI exits.
        if let Some(job) = self.job.take() {
            job.finish_async().await;
        }
        Ok(status)
    }
}

pub fn spawn_group(command: &mut Command) -> io::Result<GroupChild> {
    let job = Job::new()?;
    let mut child =
        command.creation_flags(CREATE_NEW_PROCESS_GROUP).kill_on_drop(true).spawn_with(|command| job.spawn(command))?;
    Ok(GroupChild {
        job: Some(job),
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        child,
    })
}

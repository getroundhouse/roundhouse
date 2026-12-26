use std::io;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// What `launchctl` exits with when launchd has no such job loaded, as once someone has booted it out.
const NOT_LOADED: i32 = 113;

#[derive(Debug, thiserror::Error)]
pub(crate) enum KickstartError {
    #[error("launchd has no job {0} loaded")]
    NotLoaded(String),
    #[error("launchctl didn't start {job} in {} seconds", waited.as_secs())]
    TimedOut { job: String, waited: Duration },
    #[error("launchctl kickstart {0} failed: {1}")]
    Failed(String, String),
    #[error("running launchctl: {0}")]
    Unrun(#[from] io::Error),
}

/// Has launchd start `job`, which it leaves as it is if it's running. Waits at most `for_up_to`, after which it leaves
/// `launchctl` to finish or not by itself.
pub(crate) fn kickstart(job: &str, for_up_to: Duration) -> Result<(), KickstartError> {
    let mut command = Command::new("launchctl");
    command.args(["kickstart", job]).stdin(Stdio::null());
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || drop(done.send(command.output())));
    let late = |_| KickstartError::TimedOut { job: job.to_owned(), waited: for_up_to };
    let output = finished.recv_timeout(for_up_to).map_err(late)??;
    if output.status.success() {
        return Ok(());
    }
    if output.status.code() == Some(NOT_LOADED) {
        return Err(KickstartError::NotLoaded(job.to_owned()));
    }
    Err(KickstartError::Failed(job.to_owned(), String::from_utf8_lossy(&output.stderr).trim().to_owned()))
}

//! The hub starts a provider in its own process group and talks to it over its pipes.

use std::io;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::process::{Child, Command};
use tokio::sync::{Notify, watch};
use tracing::{info, warn};

/// Dropping this leaves it running, and the task watching it reaps it.
pub(crate) struct ChildProcess {
    program: String,
    kill: Arc<Notify>,
    exited: watch::Receiver<bool>,
}

pub(crate) struct Spawned {
    pub process: ChildProcess,
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Box<dyn AsyncWrite + Send + Unpin>,
}

/// Starts `program` as the leader of a new process group, so Ctrl-C on a foreground hub goes through the hub's
/// clean shutdown, and ending it ends whatever it started.
pub(crate) fn spawn_in(program: &str, args: &[String], environment: &process::Environment) -> io::Result<Spawned> {
    let mut child = Command::new(program);
    child.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).kill_on_drop(true);
    environment.apply(child.as_std_mut());
    process::own_group(child.as_std_mut());
    let mut child = child.spawn().map_err(|e| io::Error::new(e.kind(), format!("starting {program}: {e}")))?;
    let (Some(writer), Some(reader)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other(format!("{program} started without its pipes")));
    };
    info!(name: "child.started", pid = child.id(), program, "Started a child of the hub");
    let kill = Arc::new(Notify::new());
    let (exited_tx, exited) = watch::channel(false);
    tokio::spawn(watch_child(child, kill.clone(), exited_tx));
    let process = ChildProcess { program: program.to_string(), kill, exited };
    Ok(Spawned { process, reader: Box::new(reader), writer: Box::new(writer) })
}

async fn watch_child(mut child: Child, kill: Arc<Notify>, exited: watch::Sender<bool>) {
    tokio::select! {
        _ = child.wait() => {}
        () = kill.notified() => {
            match child.id() {
                Some(pid) => process::signal_group(pid, process::Signal::Kill),
                None => drop(child.start_kill()),
            }
            let _ = child.wait().await;
        }
    }
    // With `send_replace`, because nobody may be waiting yet.
    exited.send_replace(true);
}

impl ChildProcess {
    pub(crate) fn kill(&self) {
        self.kill.notify_one();
    }

    /// Waits up to `grace` for it to exit, as it does once its stdin has closed.
    pub(crate) async fn end(&self, grace: Duration) {
        let mut exited = self.exited.clone();
        if tokio::time::timeout(grace, exited.wait_for(|done| *done)).await.is_err() {
            warn!(
                name: "child.not_stopped",
                program = self.program,
                "A child of the hub didn't stop in time, so it's being killed"
            );
            self.kill();
            let _ = exited.wait_for(|done| *done).await;
        }
    }

    #[cfg(test)]
    pub(crate) fn until_killed() -> Self {
        let kill = Arc::new(Notify::new());
        let (exits, exited) = watch::channel(false);
        let killed = kill.clone();
        tokio::spawn(async move {
            killed.notified().await;
            exits.send_replace(true);
        });
        Self { program: "a stand-in".to_string(), kill, exited }
    }

    pub(crate) fn exited(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut exited = self.exited.clone();
        async move {
            let _ = exited.wait_for(|done| *done).await;
        }
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use tokio::io::{AsyncBufReadExt, BufReader};

    use super::*;

    fn sh(script: &str) -> Spawned {
        spawn_in("sh", &["-c".into(), script.into()], &process::Environment::NONE).unwrap()
    }

    #[tokio::test]
    async fn ending_waits_for_a_command_that_exits_once_its_stdin_closes() {
        let Spawned { process: command, reader, writer } = sh("cat");
        drop(writer);

        // A grace far longer than the test waits, so ending that waits it out rather than for the command fails.
        waiting::task::for_signal(
            "ending waited out its grace for a command that had exited",
            command.end(Duration::from_mins(10)),
        )
        .await;
        drop(reader);
    }

    #[tokio::test]
    async fn ending_one_that_keeps_running_ends_its_whole_group() {
        let Spawned { process: command, reader, writer: _writer } = sh("sleep 100 & echo $!; wait");
        let mut line = String::new();
        BufReader::new(reader).read_line(&mut line).await.unwrap();
        let helper: u32 = line.trim().parse().unwrap();
        assert!(process::testing::is_running(helper));

        command.end(Duration::from_millis(100)).await;

        waiting::task::wait("what the command started outlived it", || !process::testing::is_running(helper)).await;
    }
}

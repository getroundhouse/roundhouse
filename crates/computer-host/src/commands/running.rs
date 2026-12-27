use std::pin::pin;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use process::{GroupChild, GroupGuard};
use protocol::computer::{CommandResult, End, Output};
use tokio::process::Command;
use tracing::info;

use super::output::Tail;
use crate::Cancelled;

/// How long a stream can stay open once the command has ended, as one a background process holds does.
const LAST_OUTPUT: Duration = Duration::from_secs(1);

fn empty(end: End) -> CommandResult {
    CommandResult { end, stdout: Output::new(Vec::new()), stderr: Output::new(Vec::new()), truncated: false }
}

pub(super) fn unknown() -> CommandResult {
    empty(End::Unknown)
}

pub(super) fn launch(mut command: Command, cancelled: &Cancelled, until: Instant) -> Result<GroupChild, CommandResult> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    if cancelled.now() {
        return Err(empty(End::Signalled));
    }
    if Instant::now() >= until {
        return Err(empty(End::LaunchFailed("The request expired.".into())));
    }
    let child = process::spawn_group(&mut command).map_err(|error| empty(End::LaunchFailed(error.to_string())))?;
    info!(name: "computer.command_started", pid = child.id(), "Started a command for a hub");
    Ok(child)
}

/// Follows it to its end, its limit or a request to stop, whichever is first, and gives its output either way.
pub(super) async fn run(mut child: GroupChild, limit: Duration, cancelled: Cancelled) -> CommandResult {
    let (stdout, stderr) = (Tail::default(), Tail::default());
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let mut filling = pin!(async { tokio::join!(stdout.fill(out), stderr.fill(err)) });
    let mut ending = pin!(end(child, limit, cancelled));
    let mut closed = false;
    let end = loop {
        tokio::select! {
            end = &mut ending => break end,
            _ = &mut filling, if !closed => closed = true,
        }
    };
    if !closed {
        let _ = tokio::time::timeout(LAST_OUTPUT, filling).await;
    }
    let ((stdout, some), (stderr, more)) = (stdout.take(), stderr.take());
    CommandResult { end, stdout, stderr, truncated: some || more }
}

/// What it left in the background once it exits by itself is the person's to end, as from their own terminal. One
/// that's stopped takes everything it started with it.
async fn end(mut child: GroupChild, limit: Duration, mut cancelled: Cancelled) -> End {
    let group = child.id().map(|pid| GroupGuard::new(pid, None));
    let exits = async {
        tokio::select! {
            status = child.wait() => Some(status),
            () = cancelled.requested() => None,
        }
    };
    match tokio::time::timeout(limit, exits).await {
        Ok(Some(status)) => {
            if let Some(group) = group {
                group.finished();
            }
            status.map_or(End::Unknown, ended)
        }
        Ok(None) => End::Signalled,
        Err(_) => End::TimedOut,
    }
}

fn ended(status: ExitStatus) -> End {
    status.code().map_or(End::Signalled, End::Exit)
}

//! Stands in for a worker that answers nothing once its hub has admitted it, which a test can't otherwise get. Until
//! then it does what a worker does. A file called `misbehave` that says `silent` in its state directory asks for it.

#![expect(clippy::unwrap_used, reason = "a test program, so failing loudly is what it should do")]

use std::ffi::OsStr;
use std::path::PathBuf;

use process::testing::TestProcess;
use protocol::dialing::WorkerTicket;
use worker_endpoint::WorkerEndpoint;

/// Let the worker detach as usual. Only the worker itself takes the ticket.
pub(super) fn run_if_asked() -> anyhow::Result<bool> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new("worker")) {
        return Ok(false);
    }
    let args: Vec<_> = args.collect();
    if args.iter().any(|arg| arg == "--detach") {
        return Ok(false);
    }
    let Some(dir) = args.windows(2).find(|pair| pair[0] == "--state-dir") else { return Ok(false) };
    let state_dir = PathBuf::from(&dir[1]);
    let how = match std::fs::read_to_string(state_dir.join("misbehave")) {
        Ok(how) => how,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let ticket = WorkerTicket::from_stdin(std::io::stdin().lock())?;
    // With the worker's own code, so its provider ends it as it ends a worker.
    let _claim = worker::claim_instance(&state_dir)?;
    let test = TestProcess::from_env(|name| std::env::var(name).ok());
    tokio::runtime::Runtime::new()?.block_on(async move {
        tokio::select! {
            () = misbehave(&ticket, &how) => {}
            () = TestProcess::until_gone(test) => {}
        }
    });
    Ok(true)
}

async fn misbehave(ticket: &WorkerTicket, how: &str) {
    assert_eq!(how, "silent", "an unknown way for the worker to misbehave");
    let ticket = ticket.read().unwrap();
    let silent_within = worker::Timers::from_env(|name| std::env::var(name).ok()).hub_silent_within;
    let endpoint = WorkerEndpoint::bind(&ticket.hub, None, None, silent_within).await.unwrap();
    let _admitted = endpoint.dial_admitted_v8(&ticket.secret).await.unwrap();
    std::future::pending::<()>().await;
}

//! Stands in for a worker that misbehaves once its hub has admitted it, which a test can't otherwise get. Until then it
//! does what a worker does, and then what `misbehave` in its state directory says:
//!
//! - `another-version`: answers the hub's hello as a worker that speaks another version of the worker protocol.
//! - `silent`: answers nothing.
//! - `older-and-quiet`: answers as a worker from before workers said what they hold of an agent's line, and ends its
//!   connection with no goodbye once `go-quiet` appears in its state directory.
//! - `drops-when-asked-what-it-runs`: ends its connection with no goodbye the first time it's asked which agents it's
//!   running, which is as the hub takes it up, then dials again and answers.

#![expect(clippy::unwrap_used, reason = "a test program, so failing loudly is what it should do")]

use std::ffi::OsStr;
use std::path::PathBuf;

use connection_iroh::{read_frame, write_frame};
use process::testing::TestProcess;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::WorkerTicket;
use protocol::worker::{
    HelloReply, RunningAgentsReply, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use worker_endpoint::WorkerEndpoint;

/// Let the daemon detach the worker as usual. Only the worker itself takes the ticket.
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
            () = misbehave(&ticket, &how, &state_dir) => {}
            () = TestProcess::until_gone(test) => {}
        }
    });
    Ok(true)
}

async fn misbehave(ticket: &WorkerTicket, how: &str, state_dir: &std::path::Path) {
    let ticket = ticket.read().unwrap();
    let silent_within = worker::Timers::from_env(|name| std::env::var(name).ok()).hub_silent_within;
    let endpoint = WorkerEndpoint::bind(&ticket.hub, None, None, silent_within).await.unwrap();
    let mut admitted = endpoint.dial_admitted(&ticket.secret).await.unwrap();
    match how {
        "another-version" => {
            let hello: WorkerCall = read_frame(&mut admitted.recv).await.unwrap();
            let refused = ApiError::new(ErrorCode::VersionMismatch, "stub speaks another version");
            let reply = WorkerFrame::Reply { id: hello.id, outcome: WorkerOutcome::Error(refused) };
            write_frame(&mut admitted.send, &reply).await.unwrap();
        }
        "silent" => {}
        "older-and-quiet" => answer_until_quiet(admitted, state_dir).await,
        "drops-when-asked-what-it-runs" => answer_dropping_once(&endpoint, &ticket.secret, admitted).await,
        other => panic!("unknown way for the worker to misbehave: {other:?}"),
    }
    std::future::pending::<()>().await;
}

#[expect(clippy::disallowed_methods, reason = "the pause between dials that failed")]
async fn answer_dropping_once(
    endpoint: &WorkerEndpoint,
    secret: &protocol::dialing::TicketSecret,
    mut admitted: worker_endpoint::Admitted,
) {
    let mut dropped = false;
    loop {
        while let Ok(call) = read_frame::<WorkerCall>(&mut admitted.recv).await {
            let response = match call.request {
                WorkerRequest::Hello(hello) => WorkerResponse::Hello(HelloReply {
                    durable_retries_v1: false,
                    streams: false,
                    protocol_version: hello.protocol_version,
                    build: None,
                    reports_what_it_holds: false,
                    takes_history: Vec::new(),
                }),
                WorkerRequest::RunningAgents if !dropped => {
                    dropped = true;
                    admitted.connection.close(2u32.into(), b"a connection that drops");
                    break;
                }
                WorkerRequest::RunningAgents => {
                    WorkerResponse::RunningAgents(RunningAgentsReply { agents: Vec::new() })
                }
                _ => WorkerResponse::Ok,
            };
            let reply = WorkerFrame::Reply { id: call.id, outcome: WorkerOutcome::Response(response) };
            if write_frame(&mut admitted.send, &reply).await.is_err() {
                break;
            }
        }
        admitted = loop {
            match endpoint.dial_admitted(secret).await {
                Ok(admitted) => break admitted,
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        };
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace a test's stand-in looks for the file that tells it to go quiet"
)]
async fn answer_until_quiet(mut admitted: worker_endpoint::Admitted, state_dir: &std::path::Path) {
    let connection = admitted.connection.clone();
    let quiet = state_dir.join("go-quiet");
    tokio::spawn(async move {
        while !quiet.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        connection.close(3u32.into(), b"going quiet");
    });
    while let Ok(call) = read_frame::<WorkerCall>(&mut admitted.recv).await {
        let response = match call.request {
            WorkerRequest::Hello(hello) => WorkerResponse::Hello(HelloReply {
                durable_retries_v1: false,
                streams: false,
                protocol_version: hello.protocol_version,
                build: None,
                reports_what_it_holds: false,
                takes_history: Vec::new(),
            }),
            WorkerRequest::RunningAgents => WorkerResponse::RunningAgents(RunningAgentsReply { agents: Vec::new() }),
            _ => WorkerResponse::Ok,
        };
        let reply = WorkerFrame::Reply { id: call.id, outcome: WorkerOutcome::Response(response) };
        if write_frame(&mut admitted.send, &reply).await.is_err() {
            break;
        }
    }
}

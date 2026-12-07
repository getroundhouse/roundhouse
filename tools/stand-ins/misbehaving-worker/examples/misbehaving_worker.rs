//! Stands in for a worker that misbehaves once its hub has admitted it, which a test can't otherwise get. Until then it
//! does what a worker does, and then what `MISBEHAVING_WORKER` in its hub's environment says:
//!
//! - `another-version`: answers the hub's hello as a worker that speaks another version of the worker protocol.
//! - `silent`: answers nothing.
//! - `older-and-quiet`: answers as a worker from before workers said what they hold of an agent's line, and ends its
//!   connection with no goodbye once `go-quiet` appears in its state directory.
//! - `drops-when-asked-what-it-runs`: ends its connection with no goodbye the first time it's asked which agents it's
//!   running, which is as the hub takes it up, then dials again and answers.

#![expect(clippy::unwrap_used, reason = "a test program, so failing loudly is what it should do")]

use std::ffi::OsString;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::Stdio;

use client_endpoint::{read_frame, write_frame};
use dialing::WorkerEndpoint;
use process::testing::TestProcess;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::WorkerTicket;
use protocol::worker::{
    HelloReply, RunningAgentsReply, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};

const MISBEHAVES: &str = "MISBEHAVING_WORKER";

fn main() {
    // As the daemon does, which `worker --detach` starts its worker through.
    process::testing::start_in_session_if_asked();
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let ticket = WorkerTicket::from_stdin(std::io::stdin().lock()).unwrap();
    if args.iter().any(|arg| arg == "--detach") {
        start_apart(&args, &ticket);
        return;
    }
    let state_dir = PathBuf::from(after(&args, "--state-dir"));
    std::fs::create_dir_all(&state_dir).unwrap();
    // With the worker's own code, so its provider ends it as it ends a worker.
    let claim = worker::claim_instance(&state_dir).unwrap();
    let misbehaves = std::env::var(MISBEHAVES).unwrap();
    let test = TestProcess::from_env(|name| std::env::var(name).ok());
    tokio::runtime::Runtime::new().unwrap().block_on(async move {
        tokio::select! {
            () = misbehave(&ticket, &misbehaves, &state_dir) => {}
            () = TestProcess::until_gone(test) => {}
        }
    });
    drop(claim);
}

fn start_apart(args: &[OsString], ticket: &WorkerTicket) {
    let this = std::env::current_exe().unwrap();
    let mut worker = process::Detached::new(&this, &this);
    worker
        .command()
        .args(args.iter().filter(|arg| *arg != "--detach"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log_of(args));
    #[expect(clippy::zombie_processes, reason = "never waited on, since the point is that it outlives this process")]
    let mut started = worker.spawn().unwrap();
    started.stdin.take().unwrap().write_all(ticket.line_for_stdin().as_bytes()).unwrap();
}

fn log_of(args: &[OsString]) -> Stdio {
    let Some(at) = args.iter().position(|arg| arg == "--log") else { return Stdio::null() };
    let log = std::fs::OpenOptions::new().create(true).append(true).open(&args[at + 1]).unwrap();
    Stdio::from(log)
}

fn after<'a>(args: &'a [OsString], flag: &str) -> &'a OsString {
    let at = args.iter().position(|arg| arg == flag).unwrap();
    &args[at + 1]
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
        other => panic!("{MISBEHAVES} is {other:?}, which isn't a way it misbehaves"),
    }
    std::future::pending::<()>().await;
}

#[expect(clippy::disallowed_methods, reason = "the pause between dials that failed")]
async fn answer_dropping_once(
    endpoint: &WorkerEndpoint,
    secret: &protocol::dialing::TicketSecret,
    mut admitted: dialing::Admitted,
) {
    let mut dropped = false;
    loop {
        while let Ok(call) = read_frame::<WorkerCall>(&mut admitted.recv).await {
            let response = match call.request {
                WorkerRequest::Hello(hello) => WorkerResponse::Hello(HelloReply {
                    protocol_version: hello.protocol_version,
                    build: None,
                    reports_what_it_holds: false,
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
async fn answer_until_quiet(mut admitted: dialing::Admitted, state_dir: &std::path::Path) {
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
                protocol_version: hello.protocol_version,
                build: None,
                reports_what_it_holds: false,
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

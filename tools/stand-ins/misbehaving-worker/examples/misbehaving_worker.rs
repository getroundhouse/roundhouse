//! Stands in for a worker that misbehaves once its hub has admitted it, which a test can't otherwise get. A test puts
//! it where the hub starts its workers from, and the local provider runs it as it runs a worker, as
//! `worker --ticket - --detach …`. Until it's admitted it does what a worker does: it starts itself again apart from
//! what ran it and returns, reads its ticket from its stdin, records itself in its state directory as the worker serving
//! the instance, so its provider ends it as it ends a worker, and dials the hub. Then it does what `MISBEHAVING_WORKER`
//! says, which it has from its hub's environment:
//!
//! - `another-version`: answers the hub's hello as a worker that speaks another version of the worker protocol.
//! - `silent`: answers nothing.
//! - `older-and-quiet`: answers as a worker from before workers said what they hold of an agent's line does, which says
//!   nothing of it in its hello, and ends its connection, with no goodbye, once a file named `go-quiet` appears in its
//!   state directory. It doesn't dial again.
//! - `drops-when-asked-what-it-runs`: answers the hub as a worker running nothing does, but ends its connection, with
//!   no goodbye, the first time it's asked which agents it's running, which is as the hub takes it up. It dials again,
//!   and answers.
//!
//! It holds its connection until it's ended, or its test has gone.

#![expect(clippy::unwrap_used, reason = "a test program, so failing loudly is what it should do")]

use std::ffi::OsString;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use dialing::{WorkerEndpoint, read_frame, write_frame};
use process::testing::TestProcess;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::WorkerTicket;
use protocol::worker::{
    HelloReply, RunningAgentsReply, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};

/// What says how it misbehaves.
const MISBEHAVES: &str = "MISBEHAVING_WORKER";

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut ticket = String::new();
    std::io::stdin().read_to_string(&mut ticket).unwrap();
    if args.iter().any(|arg| arg == "--detach") {
        start_apart(&args, &ticket);
        return;
    }
    let state_dir = PathBuf::from(after(&args, "--state-dir"));
    std::fs::create_dir_all(&state_dir).unwrap();
    // As a worker claims its instance, with the worker's own code, which also records it as the worker serving it.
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

/// Itself again, without `--detach`, apart from what ran it, as a worker starts itself, given `ticket` on its stdin.
fn start_apart(args: &[OsString], ticket: &str) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(args.iter().filter(|arg| *arg != "--detach"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log_of(args));
    process::detach(&mut command);
    #[expect(clippy::zombie_processes, reason = "never waited on, since the point is that it outlives this process")]
    let mut started = command.spawn().unwrap();
    started.stdin.take().unwrap().write_all(ticket.as_bytes()).unwrap();
}

/// Where a worker's stderr goes, which is the log it's given, so what stops this one, such as a claim it can't take, is
/// there for a test that fails to say.
fn log_of(args: &[OsString]) -> Stdio {
    let Some(at) = args.iter().position(|arg| arg == "--log") else { return Stdio::null() };
    let log = std::fs::OpenOptions::new().create(true).append(true).open(&args[at + 1]).unwrap();
    Stdio::from(log)
}

/// The argument after `flag`.
fn after<'a>(args: &'a [OsString], flag: &str) -> &'a OsString {
    let at = args.iter().position(|arg| arg == flag).unwrap();
    &args[at + 1]
}

/// Dials the hub with `ticket`, and once it's admitted, misbehaves as `how` says, holding its connection after.
async fn misbehave(ticket: &str, how: &str, state_dir: &std::path::Path) {
    let ticket = WorkerTicket::from(ticket.to_string()).read().unwrap();
    let endpoint = WorkerEndpoint::bind(&ticket.hub, None, None).await.unwrap();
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

/// Answers every call the hub makes of a worker as one running nothing does, over each connection it dials, and ends
/// the first connection it's asked which agents it runs on, with no goodbye. Dials again whenever a connection ends.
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

/// Answers every call as a worker running nothing does, whose hello says nothing of what it holds, until `go-quiet`
/// appears in `state_dir`, when it ends its connection with no goodbye, and goes on holding its instance.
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

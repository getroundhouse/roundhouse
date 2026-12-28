use std::path::Path;
use std::process::{Command, Stdio};

use connection_iroh::Connection;
use hub_endpoint::HubEndpoint;
use process::testing::WholeEnvironment;
use protocol::dialing::{Ticket, TicketSecret, WorkerTicket};
use tokio::io::AsyncWriteExt as _;

use crate::support::TIMEOUT;

fn worker_dir_args(dir: &Path) -> Vec<std::ffi::OsString> {
    [
        ("--log", "worker.log"),
        ("--workspaces-root", "workspaces"),
        ("--state-dir", "instance"),
        ("--clones-dir", "clones"),
    ]
    .into_iter()
    .flat_map(|(flag, name)| [flag.into(), dir.join(name).into()])
    .collect()
}

/// Give the worker a separate process group as a provider does, so ending it ends what it started too.
pub(crate) fn worker_command(dir: &Path, ticket: &WorkerTicket) -> Command {
    let mut command = WholeEnvironment::for_a_test(&dir.join("home")).command(crate::support::test_worker());
    process::own_group(&mut command);
    command
        .args(["worker", "--ticket", ticket.as_str()])
        .args(worker_dir_args(dir))
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

/// Passes over a connection that ends as it's made, as the hub does, since a worker that gives up on a slow handshake
/// closes one the hub may already have accepted.
async fn dialed(hub: &HubEndpoint) -> Connection {
    loop {
        if let Ok(connection) = hub.accept().await.unwrap().await {
            return connection;
        }
    }
}

/// A hub's endpoint, which admits nobody, and a ticket for a worker to dial it with.
async fn hub_and_ticket(dir: &Path) -> (HubEndpoint, WorkerTicket) {
    let hub = HubEndpoint::bind_worker_v7(&dir.join("endpoint.json")).await.unwrap();
    let ticket = WorkerTicket::from(&Ticket {
        hub: hub.address().await.unwrap(),
        secret: TicketSecret::from("the-secret".to_string()),
    });
    (hub, ticket)
}

fn end_worker(dir: &Path, worker_dir: &Path) {
    let ended = WholeEnvironment::for_a_test(&dir.join("home"))
        .command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker"))
        .args(["end-worker", "--now", "--state-dir"])
        .arg(worker_dir.join("instance"))
        .output()
        .unwrap();
    assert!(ended.status.success(), "{ended:?}");
}

/// The worker dials and keeps its log even if the hub's ticket pipe is still held open.
#[test]
fn a_worker_started_detached_returns_at_once_and_dials_from_its_port() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (hub, ticket) = hub_and_ticket(dir.path()).await;
        for ticket_on_stdin in [false, true] {
            let (worker_dir, port, _connection, stdin) =
                start_detached_on_a_free_port(&hub, dir.path(), &ticket, ticket_on_stdin).await;
            drop(stdin);
            // On every address, as the worker binds it, since Windows lets one address take a port bound on every
            // address, and then has that one's datagrams.
            let bound = std::net::UdpSocket::bind(("0.0.0.0", port)).is_ok();
            end_worker(dir.path(), worker_dir.path());

            assert!(!bound, "the worker holds the port it was given");
            let log = std::fs::read_to_string(worker_dir.path().join("worker.log")).unwrap();
            assert!(log.contains("\"event\":\"hub.dialing\""), "{log}");
        }
    });
}

/// Once it's detached, its log is the one place it can say why it stopped.
#[test]
fn a_detached_worker_that_cant_bind_its_port_says_why_in_its_log() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (hub, ticket) = hub_and_ticket(dir.path()).await;
        let taken = std::net::UdpSocket::bind(("0.0.0.0", 0)).unwrap();

        let started = start_detached(&hub, dir.path(), taken.local_addr().unwrap().port(), &ticket, false).await;

        assert!(started.is_none(), "it dialed from another port");
    });
}

/// Its connection, with the pipe it may have been given its ticket on still open. A port picked as free can be taken
/// before the worker binds it, as by another test picking one, so then it's started again on another.
async fn start_detached_on_a_free_port(
    hub: &HubEndpoint,
    dir: &Path,
    ticket: &WorkerTicket,
    ticket_on_stdin: bool,
) -> (tempfile::TempDir, u16, Connection, Option<tokio::process::ChildStdin>) {
    for _ in 0..PORTS_TRIED {
        let worker_dir = tempfile::tempdir_in(dir).unwrap();
        // As the worker binds it.
        let port = std::net::UdpSocket::bind(("0.0.0.0", 0)).unwrap().local_addr().unwrap().port();
        if let Some((connection, stdin)) = start_detached(hub, worker_dir.path(), port, ticket, ticket_on_stdin).await {
            return (worker_dir, port, connection, stdin);
        }
    }
    panic!("something took each of {PORTS_TRIED} free ports before the worker bound it");
}

/// Something taking one free port just as the worker binds it is rare, and taking several in a row is a fault.
const PORTS_TRIED: usize = 3;

/// `None` if the worker couldn't bind `port`.
async fn start_detached(
    hub: &HubEndpoint,
    worker_dir: &Path,
    port: u16,
    ticket: &WorkerTicket,
    ticket_on_stdin: bool,
) -> Option<(Connection, Option<tokio::process::ChildStdin>)> {
    let ticket_arg = if ticket_on_stdin { "-" } else { ticket.as_str() };
    let mut launcher = detached_worker(worker_dir, port, ticket_arg);
    let mut stdin = launcher.stdin.take();
    if let Some(pipe) = &mut stdin {
        pipe.write_all(ticket.line_for_stdin().as_bytes()).await.unwrap();
    }
    let started = tokio::time::timeout(TIMEOUT, launcher.wait_with_output())
        .await
        .expect("the launcher should exit while its ticket pipe is still open")
        .unwrap();
    assert!(started.status.success(), "{started:?}");
    let log = worker_dir.join("worker.log");
    let read = || std::fs::read_to_string(&log).unwrap_or_default();
    let failed = || read().contains("\"event\":\"worker.failed\"");
    tokio::select! {
        connection = dialed(hub) => Some((connection, stdin)),
        failed = waiting::task::up_to(TIMEOUT, failed) => {
            let log = read();
            assert!(failed, "the worker didn't dial its hub: {log}");
            assert!(log.contains("binding the endpoint"), "the worker failed otherwise: {log}");
            None
        }
    }
}

fn detached_worker(dir: &Path, port: u16, ticket_arg: &str) -> tokio::process::Child {
    tokio::process::Command::from(
        WholeEnvironment::for_a_test(&dir.join("home")).command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker")),
    )
    .args(["worker", "--ticket", ticket_arg, "--port", &port.to_string(), "--advertise"])
    .arg(format!("127.0.0.1:{port}"))
    .arg("--detach")
    .args(worker_dir_args(dir))
    .stdin(if ticket_arg == "-" { Stdio::piped() } else { Stdio::null() })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true)
    .spawn()
    .unwrap()
}

/// This lets a provider end a worker that dials as the worker finds it, rather than by its own script.
#[test]
fn end_worker_ends_the_worker_serving_its_state_directory() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (hub, ticket) = runtime.block_on(hub_and_ticket(dir.path()));
    let mut worker = worker_command(dir.path(), &ticket).spawn().unwrap();
    let _connection = runtime.block_on(async { tokio::time::timeout(TIMEOUT, dialed(&hub)).await.unwrap() });

    end_worker(dir.path(), dir.path());

    let exited = waiting::thread::until_ok(TIMEOUT, || worker.try_wait().unwrap().ok_or("the worker is still running"));
    assert!(!exited.success(), "it was killed: {exited:?}");
}

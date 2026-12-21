use std::path::Path;
use std::process::{Command, Stdio};

use connection_iroh::{read_frame, remote_key, write_frame};
use hub_endpoint::{HubEndpoint, LOOPBACK_PORTS, Relays};
use process::testing::WholeEnvironment;
use protocol::client::Outcome;
use protocol::dialing::{Admission, Admitted, Ticket, TicketSecret, WorkerTicket};
use protocol::worker::{
    Hello, WORKER_PROTOCOL_VERSION, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};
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

type AdmittedWorker =
    (connection_iroh::Connection, connection_iroh::SendStream, connection_iroh::RecvStream, String, Admission);

/// Admitted as instance `i` whatever it says, passing over a connection that ends before it says it, as the hub does.
/// A worker that gives up on a slow handshake closes a connection the hub may already have accepted.
async fn admit(hub: &HubEndpoint) -> AdmittedWorker {
    loop {
        let Ok(connection) = hub.accept().await.unwrap().await else { continue };
        let Ok((mut send, mut recv)) = connection.accept_bi().await else { continue };
        let Ok(admission) = read_frame::<Admission>(&mut recv).await else { continue };
        write_frame(&mut send, &Outcome::Response(Admitted { instance_id: "i".into() })).await.unwrap();
        let key = remote_key(&connection);
        return (connection, send, recv, key, admission);
    }
}

async fn call(
    send: &mut connection_iroh::SendStream,
    recv: &mut connection_iroh::RecvStream,
    id: u64,
    request: WorkerRequest,
) -> WorkerOutcome {
    write_frame(send, &WorkerCall { id, request }).await.unwrap();
    loop {
        match read_frame::<WorkerFrame>(recv).await.unwrap() {
            WorkerFrame::Reply { id: answering, outcome } if answering == id => return outcome,
            _ => {}
        }
    }
}

/// Binds the endpoint with the key and port the hub in `data_dir` keeps, so the worker an earlier hub left dials it as
/// it would the next hub.
pub(crate) struct NextHub {
    runtime: tokio::runtime::Runtime,
    hub: HubEndpoint,
    connection: connection_iroh::Connection,
    send: connection_iroh::SendStream,
    recv: connection_iroh::RecvStream,
}

impl NextHub {
    pub(crate) fn admitting(data_dir: &Path) -> Self {
        Self::with_hello(data_dir, hello())
    }

    fn with_hello(data_dir: &Path, offer: Hello) -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let key_file = data_dir.join(protocol::paths::LOOPBACK_WORKER_ENDPOINT_FILE);
        let (hub, connection, send, recv) = runtime.block_on(async {
            let hub = HubEndpoint::bind(&key_file, Relays::None, LOOPBACK_PORTS, None).await.unwrap();
            let (connection, send, recv, _, _) = tokio::time::timeout(TIMEOUT, admit(&hub)).await.unwrap();
            (hub, connection, send, recv)
        });
        let mut next = Self { runtime, hub, connection, send, recv };
        let streams = offer.streams;
        let greeted = next.call(1, WorkerRequest::Hello(offer));
        assert!(
            matches!(&greeted, WorkerOutcome::Response(WorkerResponse::Hello(r)) if r.streams == streams),
            "{greeted:?}"
        );
        next
    }

    /// Passes over whatever else the worker sends first, such as what its watches find.
    pub(crate) fn call(&mut self, id: u64, request: WorkerRequest) -> WorkerOutcome {
        let (send, recv) = (&mut self.send, &mut self.recv);
        self.runtime.block_on(async { tokio::time::timeout(TIMEOUT, call(send, recv, id, request)).await.unwrap() })
    }

    pub(crate) fn frame_until<T>(&mut self, what: &str, wanted: impl Fn(WorkerFrame) -> Option<T>) -> T {
        let recv = &mut self.recv;
        self.runtime.block_on(waiting::task::for_signal(what, async {
            loop {
                if let Some(found) = wanted(read_frame::<WorkerFrame>(recv).await.unwrap()) {
                    return found;
                }
            }
        }))
    }

    pub(crate) fn close(mut self) {
        let _ = self.send.finish();
        self.runtime.block_on(self.hub.close());
    }
}

fn hello() -> Hello {
    Hello {
        durable_retries_v1: false,
        streams: false,
        protocol_version: WORKER_PROTOCOL_VERSION,
        oldest_protocol_version: None,
        metrics_v1: false,
        keep_running_without_hub: true,
    }
}

async fn assert_empty_setup_log(connection: &connection_iroh::Connection) {
    let calls = connection_rpc::Calls::new(connection.clone());
    let call = calls.call(br#"{"method":"setup_log"}"#, protocol::rpc::Route::Call);
    let reply = waiting::task::for_signal("independent stream setup_log call", call).await.unwrap();
    let decoded = protocol::frame::decode::<serde_json::Value>(&reply).unwrap();
    assert_eq!(decoded, serde_json::json!({"response":{"text":""}}));
}

#[test]
fn an_unacknowledged_batch_waits_for_a_hub_that_offers_metrics_again() {
    use protocol::worker::metrics::{Batch, MAX_FRAME};

    use crate::support::{TestDaemon, log_events, next_log_event, wait_for_turn_end};

    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    client.session_prompt(&chat.id, "say:ready", None).unwrap();
    wait_for_turn_end(&client, &chat.id, 1);
    drop(client);
    crate::carrying_on::restart(&mut daemon);

    let worker_log = protocol::paths::worker_log(&daemon.paths().worker_logs_dir, &workspace.instance_id);
    let spawned = |seen| next_log_event(&worker_log, "worker.metrics_delivery", seen)["fields"]["spawned"].as_bool();
    let before = log_events(&worker_log, "worker.metrics_delivery").len();
    let connect =
        |metrics_v1| NextHub::with_hello(&daemon.paths().data_dir, Hello { streams: true, metrics_v1, ..hello() });
    let read = |hub: &NextHub| -> Batch {
        hub.runtime.block_on(waiting::task::for_signal("worker metrics batch", async {
            let (_receipt, mut stream) = hub.connection.accept_bi().await.unwrap();
            rrpc::decode(&stream.read_to_end(MAX_FRAME).await.unwrap()).unwrap()
        }))
    };

    let first = connect(true);
    let decisions_0 = spawned(before);
    let sent = read(&first);
    first.close();

    let older = connect(false);
    let decisions_1 = spawned(before + 1);
    older.runtime.block_on(async {
        assert_empty_setup_log(&older.connection).await;
        tokio::select! {
            biased;
            _ = older.connection.accept_bi() => panic!("the worker sent a batch without an offer"),
            () = std::future::ready(()) => {}
        }
    });
    older.close();
    let mut last = connect(true);
    let decisions_2 = spawned(before + 2);
    let replay = read(&last);

    assert_eq!([decisions_0, decisions_1, decisions_2], [Some(true), Some(false), Some(true)]);
    assert_eq!((replay.sequence, replay.otlp), (sent.sequence, sent.otlp));
    assert_eq!(last.call(2, WorkerRequest::Stop), WorkerOutcome::Response(WorkerResponse::Ok));
    last.close();
}

/// A worker whose connection drops, as when its hub restarts, dials again with the same key.
#[test]
fn a_worker_given_a_ticket_dials_its_hub_and_dials_again_once_the_connection_drops() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let hub =
            HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
        let secret = TicketSecret::from("the-secret".to_string());
        let ticket = WorkerTicket::from(&Ticket {
            hub: hub.address().await.unwrap(),
            secret: secret.clone(),
            protocol: protocol::dialing::WorkerProtocol::Legacy,
        });
        let mut worker = worker_command(dir.path(), &ticket).spawn().unwrap();

        let (first, mut send, mut recv, key, said) = tokio::time::timeout(TIMEOUT, admit(&hub)).await.unwrap();
        let offer = Hello { streams: true, ..hello() };
        let greeted = call(&mut send, &mut recv, 1, WorkerRequest::Hello(offer)).await;
        assert!(matches!(&greeted, WorkerOutcome::Response(WorkerResponse::Hello(reply)) if reply.streams));
        let (mut held, _reply) = first.open_bi().await.unwrap();
        held.write_all(br#"{"method":"file_read","#).await.unwrap();
        assert_empty_setup_log(&first).await;
        first.close(0u32.into(), b"the hub went");
        let (_again, mut send, mut recv, key_again, said_again) =
            tokio::time::timeout(TIMEOUT, admit(&hub)).await.unwrap();
        let greeted_again = call(&mut send, &mut recv, 1, WorkerRequest::Hello(hello())).await;
        // The next hub didn't offer streams. The very same RPC now needs a tagged reply on control.
        let setup = WorkerRequest::SetupLog(protocol::worker::SetupLog { path: String::new() });
        let log = call(&mut send, &mut recv, 2, setup).await;
        assert!(matches!(log, WorkerOutcome::Response(WorkerResponse::SetupLog(log)) if log.text.is_empty()));
        let stopped = call(&mut send, &mut recv, 3, WorkerRequest::Stop).await;
        send.finish().unwrap();
        let exited =
            waiting::thread::until_ok(TIMEOUT, || worker.try_wait().unwrap().ok_or("the worker is still running"));

        assert_eq!((said.secret, said_again.secret), (secret.clone(), secret));
        assert!(matches!(greeted, WorkerOutcome::Response(WorkerResponse::Hello(_))), "{greeted:?}");
        assert_eq!(key_again, key, "the same worker, by its key");
        assert!(matches!(&greeted_again, WorkerOutcome::Response(WorkerResponse::Hello(reply)) if !reply.streams));
        assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
        assert!(exited.success(), "{exited:?}");
        let log = std::fs::read_to_string(dir.path().join("worker.log")).unwrap();
        assert!(log.contains("\"event\":\"hub.admitted\""), "{log}");
    });
}

/// The worker dials and keeps its log even if the hub's ticket pipe is still held open.
#[test]
fn a_worker_started_detached_returns_at_once_and_dials_from_its_port() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let hub =
            HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
        let ticket = WorkerTicket::from(&Ticket {
            hub: hub.address().await.unwrap(),
            secret: TicketSecret::from("the-secret".to_string()),
            protocol: protocol::dialing::WorkerProtocol::Legacy,
        });
        for ticket_on_stdin in [false, true] {
            let (worker_dir, port, admitted, stdin) =
                start_detached_on_a_free_port(&hub, dir.path(), &ticket, ticket_on_stdin).await;
            let (_connection, mut send, mut recv, _, _) = admitted;
            drop(stdin);
            // On every address, as the worker binds it, since Windows lets one address take a port bound on every
            // address, and then has that one's datagrams.
            let bound = std::net::UdpSocket::bind(("0.0.0.0", port)).is_ok();
            let stopped = call(&mut send, &mut recv, 1, WorkerRequest::Stop).await;
            send.finish().unwrap();

            assert!(!bound, "the worker holds the port it was given");
            assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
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
        let hub =
            HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
        let ticket = WorkerTicket::from(&Ticket {
            hub: hub.address().await.unwrap(),
            secret: TicketSecret::from("the-secret".to_string()),
            protocol: protocol::dialing::WorkerProtocol::Legacy,
        });
        let taken = std::net::UdpSocket::bind(("0.0.0.0", 0)).unwrap();

        let started = start_detached(&hub, dir.path(), taken.local_addr().unwrap().port(), &ticket, false).await;

        assert!(started.is_none(), "it dialed from another port");
    });
}

/// Admitted, with the pipe it may have been given its ticket on still open. A port picked as free can be taken before
/// the worker binds it, as by another test picking one, so then it's started again on another.
async fn start_detached_on_a_free_port(
    hub: &HubEndpoint,
    dir: &Path,
    ticket: &WorkerTicket,
    ticket_on_stdin: bool,
) -> (tempfile::TempDir, u16, AdmittedWorker, Option<tokio::process::ChildStdin>) {
    for _ in 0..PORTS_TRIED {
        let worker_dir = tempfile::tempdir_in(dir).unwrap();
        // As the worker binds it.
        let port = std::net::UdpSocket::bind(("0.0.0.0", 0)).unwrap().local_addr().unwrap().port();
        if let Some((admitted, stdin)) = start_detached(hub, worker_dir.path(), port, ticket, ticket_on_stdin).await {
            return (worker_dir, port, admitted, stdin);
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
) -> Option<(AdmittedWorker, Option<tokio::process::ChildStdin>)> {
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
        admitted = admit(hub) => Some((admitted, stdin)),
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
    let hub = runtime
        .block_on(HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None))
        .unwrap();
    let secret = TicketSecret::from("the-secret".to_string());
    let ticket = WorkerTicket::from(&Ticket {
        hub: runtime.block_on(hub.address()).unwrap(),
        secret,
        protocol: protocol::dialing::WorkerProtocol::Legacy,
    });
    let mut worker = worker_command(dir.path(), &ticket).spawn().unwrap();
    let _admitted = runtime.block_on(async { tokio::time::timeout(TIMEOUT, admit(&hub)).await.unwrap() });

    let ended = WholeEnvironment::for_a_test(&dir.path().join("home"))
        .command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker"))
        .args(["end-worker", "--now", "--state-dir"])
        .arg(dir.path().join("instance"))
        .output()
        .unwrap();

    assert!(ended.status.success(), "{ended:?}");
    let exited = waiting::thread::until_ok(TIMEOUT, || worker.try_wait().unwrap().ok_or("the worker is still running"));
    assert!(!exited.success(), "it was killed: {exited:?}");
}

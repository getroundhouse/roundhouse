//! Stands in for a hub of another build, which a test can't otherwise get. As a client sees it across a real protocol
//! break, it refuses every hello, and all that still works is seeing it and stopping it. With `--speaks-this-protocol`
//! it takes a hello, as an older build would, and serves a hub with nothing in it to a client that follows the hub, so
//! the app can use it, refuses `agent_list` as unsupported, as a build from before hubs described their agents would,
//! and refuses anything else. It
//! holds the same lock as a real hub, and lets go of it before it exits, as a real hub does. A test can change how many
//! agents it says are running, as if some had started or finished, by writing the number to [`RUNNING`] in its data
//! directory, and how many requests it has under way besides the one asking, by writing to [`REQUESTS`]. Asked to stop
//! if it's idle, it goes by what it says then, as a hub does, unless it's told to be from before a hub could decide
//! that, or to turn out busy. With `--keeps-workers` it says it keeps its workers, and asked to restart, it goes once
//! no setup script is running, as a hub does, as many as it says are until a test writes another number to
//! [`SETUPS`], unless they're told to end as it's asked, and leaves [`RESTARTED`] to say it restarted rather than
//! stopped. While a test leaves [`STATUS_HELD`] in its data directory, it reads its status as it's asked, and holds the
//! answer back until the file has gone, saying so with [`STATUS_HOLDING`], so a client's read is under way.

#![expect(clippy::unwrap_used, clippy::expect_used, reason = "a test program, so failing loudly is what it should do")]

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use clap::Parser;
use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::{
    ApiError, ClientFrame, ClientRequest, ClientResponse, ErrorCode, HelloReply, HubFrame, HubNotice, HubStatus,
    ReplyOutcome, admin, subscriptions,
};
use protocol::model::{Linking, Repo, RepoId, RepoOrigin, Rev};
use protocol::paths::Paths;

#[derive(Parser)]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own, which a test passes or leaves out")]
struct Args {
    /// How many agents it says are running, until a test writes another number to [`RUNNING`].
    #[arg(long, default_value_t = 0)]
    running: u32,
    /// How many requests it says it has under way besides the one asking, such as creating a workspace, until a test
    /// writes another number to [`REQUESTS`].
    #[arg(long, default_value_t = 0)]
    requests: u32,
    /// Say it was started by hand, so a client mustn't restart it.
    #[arg(long)]
    not_on_demand: bool,
    /// Be on the far side of the break from this build, rather than the near side.
    #[arg(long)]
    newer: bool,
    /// Take a hello, rather than being across a real break.
    #[arg(long)]
    speaks_this_protocol: bool,
    /// Which build it says it is.
    #[arg(long)]
    build: Option<u64>,
    /// What it does when asked to stop only if it's idle.
    #[arg(long, value_enum, default_value_t = IfIdle::Decides)]
    asked_to_stop_if_idle: IfIdle,
    /// Say it keeps its workers, so restarting it leaves its agents running, and take a restart.
    #[arg(long)]
    keeps_workers: bool,
    /// How many setup scripts it says are running, until a test writes another number to [`SETUPS`].
    #[arg(long, default_value_t = 0)]
    setups: u32,
    /// Have its setup scripts end just as it's asked to restart, after a client saw them running, so it goes at once.
    #[arg(long)]
    setups_end_as_it_restarts: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum IfIdle {
    /// Goes by what it says is running then, as a hub does.
    Decides,
    /// Has an agent start first, as a prompt sent after it last said it was idle would, so it refuses, and says one
    /// is running from then on.
    Busy,
}

/// The files in its data directory that say how many agents are running, and how many requests are under way besides
/// the one asking, once a test has written them.
const RUNNING: &str = "stand-in-running";
const REQUESTS: &str = "stand-in-requests";
const SETUPS: &str = "stand-in-setups";

/// While this is in its data directory, an answer to a status read waits, and it leaves the second there meanwhile.
const STATUS_HELD: &str = "stand-in-status-held";
const STATUS_HOLDING: &str = "stand-in-status-holding";

/// What it leaves in its data directory as it goes for a restart.
const RESTARTED: &str = "stand-in-restarted";

/// What a test has written to this file, or else `otherwise`.
fn written(paths: &Paths, file: &str, otherwise: u32) -> u32 {
    let written = std::fs::read_to_string(paths.data_dir.join(file)).ok();
    written.and_then(|n| n.trim().parse().ok()).unwrap_or(otherwise)
}

/// One connection's way back to its client, which replies and notices share.
type Writer = Arc<Mutex<UnixStream>>;

fn send(writer: &Writer, frame: &HubFrame) -> bool {
    writer.lock().write_all(&protocol::frame::encode(frame).unwrap()).is_ok()
}

fn reply(writer: &Writer, id: u64, outcome: ReplyOutcome) {
    send(writer, &HubFrame::Reply { id, outcome });
}

/// Tells a client following the hub that one of its records has changed whenever a test changes how many agents are running from
/// `said`, as a real hub sends the session that started or finished. The record is a repository, which is simpler to
/// make.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace the stand-in looks again at how many agents a test has said are running"
)]
fn notice_agents(writer: &Writer, subscription_id: u64, mut said: u32, args: &Args, paths: &Paths) {
    for rev in 1.. {
        let running = loop {
            std::thread::sleep(Duration::from_millis(10));
            let running = written(paths, RUNNING, args.running);
            if running != said {
                break running;
            }
        };
        said = running;
        let repo = Repo {
            id: RepoId::from("stand-in"),
            name: "stand-in".to_string(),
            origin: RepoOrigin::Checkout { path: "/stand-in".to_string() },
            link: Linking::NoAddress,
            created_at_ms: 0,
            rev: Rev::new(rev),
        };
        if !send(writer, &HubFrame::Notice { subscription_id, notice: HubNotice::Repo(repo) }) {
            return;
        }
    }
}

/// Which of the starts `subscribe` asks for follows the hub, which is all it serves, with nothing in it, and the rest,
/// which it refuses as a hub with nothing of them would.
fn followed(subscribe: subscriptions::Subscribe) -> (Option<u64>, Vec<subscriptions::Refused>) {
    let (mut hub, mut refused) = (None, Vec::new());
    for subscriptions::Subscription { subscription_id, follow, .. } in subscribe.start {
        if follow == subscriptions::Follow::Hub {
            hub = Some(subscription_id);
        } else {
            let error = ApiError::new(ErrorCode::NotFound, "a stand-in hub has nothing of that");
            refused.push(subscriptions::Refused { subscription_id, error });
        }
    }
    (hub, refused)
}

fn status(args: &Args, paths: &Paths) -> HubStatus {
    let running = written(paths, RUNNING, args.running);
    HubStatus {
        pid: std::process::id(),
        hub_version: "from-before-the-break".to_string(),
        protocol_version: if args.speaks_this_protocol {
            protocol::client::CLIENT_PROTOCOL_VERSION
        } else if args.newer {
            protocol::client::CLIENT_PROTOCOL_VERSION + 1
        } else {
            protocol::client::CLIENT_PROTOCOL_VERSION - 1
        },
        started_at_ms: 0,
        workers: running,
        running_sessions: running,
        clients: 1,
        on_demand: !args.not_on_demand,
        started_by: None,
        build_number: args.build,
        running_setups: written(paths, SETUPS, args.setups),
        requests: 1 + written(paths, REQUESTS, args.requests),
        keeping_awake: false,
        keeps_workers: args.keeps_workers,
        oldest_protocol_version: None,
        oldest_running_worker_protocol: None,
        open_terminals: 0,
    }
}

fn serve(stream: UnixStream, args: &Arc<Args>, paths: &Arc<Paths>) {
    let writer = Arc::new(Mutex::new(stream.try_clone().unwrap()));
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let request: ClientFrame = protocol::frame::decode(line.as_bytes()).unwrap();
        match request.request {
            ClientRequest::Hello(_) if args.speaks_this_protocol => {
                let answer = ClientResponse::Hello(HelloReply {
                    protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
                    hub_version: "stand-in".to_string(),
                });
                reply(&writer, request.id, ReplyOutcome::Response(answer));
            }
            ClientRequest::Subscribe(subscribe) if args.speaks_this_protocol => {
                // How many it says are running as the client subscribes, before it replies, as a real hub's records go
                // on from its list then. Read by the thread that tells of changes, it would be read whenever that
                // thread started, which can be after the client has caught up and a test has changed it, and that
                // change would never be told.
                let said = written(paths, RUNNING, args.running);
                let (hub, refused) = followed(subscribe);
                let subscribed = ClientResponse::Subscribed(subscriptions::Subscribed { refused });
                reply(&writer, request.id, ReplyOutcome::Response(subscribed));
                if let Some(subscription_id) = hub {
                    let listed = Listed::Hub(Box::default());
                    send(&writer, &HubFrame::Listed { subscription_id, listed });
                    let (writer, args, paths) = (writer.clone(), args.clone(), paths.clone());
                    std::thread::spawn(move || notice_agents(&writer, subscription_id, said, &args, &paths));
                }
            }
            // Its records hold no chat, so it describes no agent a chat runs.
            ClientRequest::AgentList if args.speaks_this_protocol => {
                let agents = ClientResponse::Agents(admin::Agents { agents: Vec::new() });
                reply(&writer, request.id, ReplyOutcome::Response(agents));
            }
            ClientRequest::HubStatus => answer_status(&writer, request.id, args, paths),
            ClientRequest::HubShutdown => stop(&writer, request.id, paths),
            ClientRequest::HubRestart if args.keeps_workers => {
                reply(&writer, request.id, ReplyOutcome::Response(ClientResponse::Ok));
                let (args, paths) = (args.clone(), paths.clone());
                std::thread::spawn(move || restart(&args, &paths));
            }
            ClientRequest::HubShutdownIfIdle if args.speaks_this_protocol => {
                if args.asked_to_stop_if_idle == IfIdle::Busy {
                    std::fs::write(paths.data_dir.join(RUNNING), "1").unwrap();
                }
                if status(args, paths).is_idle() {
                    stop(&writer, request.id, paths);
                }
                let busy = ApiError::new(ErrorCode::Conflict, "the hub is busy, so it wasn't stopped");
                reply(&writer, request.id, ReplyOutcome::Error(busy));
            }
            _ => {
                let refused = ApiError::new(ErrorCode::VersionMismatch, "this hub is from before a real break");
                reply(&writer, request.id, ReplyOutcome::Error(refused));
                return;
            }
        }
    }
}

/// Goes once no setup script is running, as a hub asked to restart does, leaving [`RESTARTED`] behind.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace the stand-in looks again whether the setup scripts a test said are running have ended"
)]
fn restart(args: &Args, paths: &Paths) -> ! {
    while !args.setups_end_as_it_restarts && written(paths, SETUPS, args.setups) > 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(paths.data_dir.join(RESTARTED), "").unwrap();
    go(paths);
}

/// Answers a status read with what it says now, at once, or once a test lets it go while it leaves [`STATUS_HELD`].
fn answer_status(writer: &Writer, id: u64, args: &Args, paths: &Arc<Paths>) {
    let status = ClientResponse::HubStatus(status(args, paths));
    if !paths.data_dir.join(STATUS_HELD).exists() {
        return reply(writer, id, ReplyOutcome::Response(status));
    }
    let (writer, paths) = (writer.clone(), paths.clone());
    std::thread::spawn(move || {
        hold_while_asked(&paths);
        reply(&writer, id, ReplyOutcome::Response(status));
    });
}

/// Waits while a test leaves [`STATUS_HELD`], saying so with [`STATUS_HOLDING`].
#[expect(clippy::disallowed_methods, reason = "the pace the stand-in looks again whether a test has let it go")]
fn hold_while_asked(paths: &Paths) {
    std::fs::write(paths.data_dir.join(STATUS_HOLDING), "").unwrap();
    while paths.data_dir.join(STATUS_HELD).exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = std::fs::remove_file(paths.data_dir.join(STATUS_HOLDING));
}

/// Says it's stopping, and goes.
fn stop(writer: &Writer, id: u64, paths: &Paths) -> ! {
    reply(writer, id, ReplyOutcome::Response(ClientResponse::Ok));
    go(paths);
}

/// The lock a hub holds, which it takes as it starts.
static LOCK: OnceLock<std::fs::File> = OnceLock::new();

/// Lets go of the socket and the lock, and exits. Of the lock before it exits, as a hub does, since a client that sees
/// this go starts the next hub at once, which needs the lock, and a process's files close as it exits in no promised
/// order.
fn go(paths: &Paths) -> ! {
    let _ = std::fs::remove_file(&paths.socket);
    LOCK.get().unwrap().unlock().unwrap();
    std::process::exit(0);
}

fn main() {
    let args = Arc::new(Args::parse());
    let paths = Arc::new(protocol::paths::resolve(|name| std::env::var(name).ok()).expect("find the hub's paths"));
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    let lock = LOCK.get_or_init(|| std::fs::File::create(&paths.lock).unwrap());
    lock.try_lock().unwrap();
    let _ = std::fs::remove_file(&paths.socket);
    let listener = UnixListener::bind(&paths.socket).unwrap();
    for stream in listener.incoming() {
        let (stream, args, paths) = (stream.unwrap(), args.clone(), paths.clone());
        std::thread::spawn(move || serve(stream, &args, &paths));
    }
}

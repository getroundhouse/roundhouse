#![expect(clippy::unwrap_used, clippy::expect_used, reason = "a test program, so failing loudly is what it should do")]

use std::future::ready;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use clap::Parser;
use parking_lot::Mutex;
use protocol::client::hub::{Hub, HubStatus as Status, Nearby, NearbyOffer};
use protocol::client::listed::Listed;
use protocol::client::{
    ApiError, ClientFrame, ClientRequest, ClientResponse, ErrorCode, HelloReply, HubFrame, HubNotice, HubStatus,
    ReplyOutcome, admin, subscriptions,
};
use protocol::model::{Linking, Project, ProjectId, RepoOrigin, Rev};
use protocol::paths::Paths;
use rrpc::{Context, Error, Feed, HandlerResult};

#[derive(Parser)]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag, which a test passes or leaves out")]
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

const RUNNING: &str = "stand-in-running";
const REQUESTS: &str = "stand-in-requests";
const SETUPS: &str = "stand-in-setups";

const STATUS_HELD: &str = "stand-in-status-held";
const STATUS_HOLDING: &str = "stand-in-status-holding";

const RESTARTED: &str = "stand-in-restarted";
const VERSION: &str = "stand-in";

fn written(paths: &Paths, file: &str, otherwise: u32) -> u32 {
    let written = std::fs::read_to_string(paths.data_dir.join(file)).ok();
    written.and_then(|n| n.trim().parse().ok()).unwrap_or(otherwise)
}

type Writer = Arc<Mutex<UnixStream>>;

fn send(writer: &Writer, frame: &HubFrame) -> bool {
    writer.lock().write_all(&protocol::frame::encode(frame).unwrap()).is_ok()
}

fn reply(writer: &Writer, id: u64, outcome: ReplyOutcome) {
    send(writer, &HubFrame::Reply { id, outcome });
}

/// Sends a changed repository, where a real hub sends the session that started or finished, since it's simpler to make.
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
        let repo = Project {
            archived_at_ms: None,
            images: Vec::new(),
            workspace_scripts: None,
            machines: std::collections::BTreeMap::new(),
            id: ProjectId::from("stand-in"),
            name: "stand-in".to_string(),
            origin: RepoOrigin::Checkout { path: "/stand-in".to_string() },
            link: Linking::NoAddress,
            created_at_ms: 0,
            rev: Rev::new(rev),
            github_account: None,
            tool_servers: None,
        };
        if !send(writer, &HubFrame::Notice { subscription_id, notice: HubNotice::Project(repo) }) {
            return;
        }
    }
}

fn followed(subscribe: subscriptions::Subscribe) -> (Option<u64>, Vec<subscriptions::Refused>) {
    let (mut hub, mut refused) = (None, Vec::new());
    for subscriptions::Subscription { subscription_id, subject, .. } in subscribe.start {
        if subject == subscriptions::Subject::Hub {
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
        hub_version: VERSION.to_string(),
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
            ClientRequest::Hello(hello) if args.speaks_this_protocol => {
                let answer = ClientResponse::Hello(HelloReply {
                    client_7_companion: hello.client_7_companion,
                    durable_retries_v1: false,
                    streams: false,
                    protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
                    hub_version: VERSION.to_string(),
                });
                reply(&writer, request.id, ReplyOutcome::Response(answer));
            }
            ClientRequest::Subscribe(subscribe) if args.speaks_this_protocol => {
                // Read before replying rather than in the thread, which can start after a test has changed it, and
                // that change would never be told.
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

            ClientRequest::AgentList if args.speaks_this_protocol => {
                let agents = ClientResponse::Agents(admin::Agents { agents: Vec::new() });
                reply(&writer, request.id, ReplyOutcome::Response(agents));
            }
            ClientRequest::ClientInUse(_) if args.speaks_this_protocol => {
                reply(&writer, request.id, ReplyOutcome::Response(ClientResponse::Ok));
            }
            ClientRequest::HubStatus if args.speaks_this_protocol => answer_status(&writer, request.id, args, paths),
            ClientRequest::HubShutdown if args.speaks_this_protocol => stop(&writer, request.id, paths),
            ClientRequest::HubRestart if args.speaks_this_protocol && args.keeps_workers => {
                reply(&writer, request.id, ReplyOutcome::Response(ClientResponse::Ok));
                let (args, paths) = (args.clone(), paths.clone());
                std::thread::spawn(move || restart(&args, &paths));
            }
            ClientRequest::HubShutdownIfIdle if args.speaks_this_protocol => {
                if args.asked_to_stop_if_idle == IfIdle::Busy {
                    std::fs::write(paths.data_dir.join(RUNNING), "1").unwrap();
                }
                let mut current = status(args, paths);
                current.requests = current.requests.saturating_sub(1);
                if current.is_idle() {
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

#[expect(clippy::disallowed_methods, reason = "the pace the stand-in looks again whether a test has let it go")]
fn hold_while_asked(paths: &Paths) {
    std::fs::write(paths.data_dir.join(STATUS_HOLDING), "").unwrap();
    while paths.data_dir.join(STATUS_HELD).exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = std::fs::remove_file(paths.data_dir.join(STATUS_HOLDING));
}

fn stop(writer: &Writer, id: u64, paths: &Paths) -> ! {
    reply(writer, id, ReplyOutcome::Response(ClientResponse::Ok));
    go(paths);
}

static LOCK: OnceLock<std::fs::File> = OnceLock::new();

struct Application {
    args: Arc<Args>,
    paths: Arc<Paths>,
}

impl Hub for Application {
    async fn status(&self, _: Context) -> rrpc::Result<Feed<Status, Status>> {
        let mut reading = status(&self.args, &self.paths);
        reading.requests = reading.requests.saturating_sub(1);
        if self.paths.data_dir.join(STATUS_HELD).exists() {
            let paths = self.paths.clone();
            tokio::task::spawn_blocking(move || hold_while_asked(&paths)).await.map_err(|_| Error::Internal)?;
        }
        Ok(Feed::new(Status { through: Rev::default(), reading }, 0))
    }

    fn restart(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        if !self.args.keeps_workers {
            return ready(Err(Error::Unsupported));
        }
        let (args, paths) = (self.args.clone(), self.paths.clone());
        std::thread::spawn(move || restart(&args, &paths));
        ready(cx.reply(()))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        let paths = self.paths.clone();
        std::thread::spawn(move || go(&paths));
        ready(cx.reply(()))
    }

    fn nearby(&self, _: Context, _: NearbyOffer) -> impl Future<Output = HandlerResult<Nearby>> {
        ready(Err(Error::Unsupported))
    }
}

/// Where it listens in the hub's data directory, which its door passes clients on to. Shorter than the name of the
/// hub's socket, which a socket's path limit allowed for.
const LISTENS_AT: &str = "in.sock";

/// Lets go of the lock before it exits, as a hub does, since a client that sees this go starts the next hub at once,
/// and a process's files close as it exits in no promised order.
fn go(paths: &Paths) -> ! {
    let _ = std::fs::remove_file(paths.data_dir.join(LISTENS_AT));
    LOCK.get().unwrap().unlock().unwrap();
    std::process::exit(0);
}

pub(super) fn main() {
    let args = Arc::new(Args::parse());
    let paths = Arc::new(protocol::paths::resolve(|name| std::env::var(name).ok()).expect("find the hub's paths"));
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    let lock = LOCK.get_or_init(|| std::fs::File::create(&paths.lock).unwrap());
    // Waits, as a hub does, since a client looking for a hub, such as the test waiting for this one to listen, holds a
    // shared lock for a moment.
    lock.lock().unwrap();
    // As a hub does, since it's how a client tells this hub from the next, which can take the lock as soon as it goes.
    let mut pid = lock;
    pid.write_all(std::process::id().to_string().as_bytes()).unwrap();
    let socket = paths.data_dir.join(LISTENS_AT);
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    // A client reaches it as it reaches a hub, while it holds the lock. Open until it exits.
    let _door = if args.speaks_this_protocol {
        local_hub::Door::with_application(&paths, &socket, Application { args: args.clone(), paths: paths.clone() })
    } else {
        local_hub::Door::control_only(&paths, &socket)
    }
    .unwrap();
    for stream in listener.incoming() {
        let (stream, args, paths) = (stream.unwrap(), args.clone(), paths.clone());
        std::thread::spawn(move || serve(stream, &args, &paths));
    }
}

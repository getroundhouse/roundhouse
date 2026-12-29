#![expect(clippy::unwrap_used, clippy::expect_used, reason = "a test program, so failing loudly is what it should do")]

use std::future::ready;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use clap::Parser;
use protocol::client::hub::{Hub, HubStatus as Status, Nearby, NearbyOffer};
use protocol::client::listed::Listed;
use protocol::client::system_permissions::LastSystemPermissions;
use protocol::client::{
    ApiError, ClientFrame, ClientRequest, ClientResponse, ErrorCode, HelloReply, HubFrame, HubStatus, ReplyOutcome,
    admin, subscriptions,
};
use protocol::model::Rev;
use protocol::paths::Paths;
use rrpc::{Context, Error, Feed, HandlerResult};

#[derive(Parser)]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag, which a test passes or leaves out")]
struct Args {
    /// How many agents it says are running, until a test writes another number to [`RUNNING`].
    #[arg(long, default_value_t = 0)]
    running: u32,
    /// Requests under way besides the one asking.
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
    /// How many setup scripts it says are running, until a test writes another number to [`SETUPS`].
    #[arg(long, default_value_t = 0)]
    setups: u32,
    /// Have its setup scripts end just as it's asked to restart, after a client saw them running, so it goes at once.
    #[arg(long)]
    setups_end_as_it_restarts: bool,
    /// A prompt guard can keep the hub running even once status says it is idle.
    #[arg(long)]
    pending_prompt: bool,
}

const RUNNING: &str = "stand-in-running";
const SETUPS: &str = "stand-in-setups";

const RESTARTED: &str = "stand-in-restarted";
const VERSION: &str = "stand-in";

fn written(paths: &Paths, file: &str, otherwise: u32) -> u32 {
    let written = std::fs::read_to_string(paths.data_dir.join(file)).ok();
    written.and_then(|n| n.trim().parse().ok()).unwrap_or(otherwise)
}

fn send(mut writer: &UnixStream, frame: &HubFrame) {
    let _ = writer.write_all(&protocol::frame::encode(frame).unwrap());
}

fn reply(writer: &UnixStream, id: u64, outcome: ReplyOutcome) {
    send(writer, &HubFrame::Reply { id, outcome });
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
        requests: 1 + args.requests,
        keeping_awake: false,
        keeps_workers: true,
        oldest_protocol_version: None,
        oldest_running_worker_protocol: None,
        open_terminals: written(paths, "stand-in-terminals", 0),
    }
}

fn serve(writer: &UnixStream, args: &Args, paths: &Paths) {
    for line in BufReader::new(writer).lines() {
        let Ok(line) = line else { return };
        let request: ClientFrame = protocol::frame::decode(line.as_bytes()).unwrap();
        match request.request {
            ClientRequest::Hello(hello) if args.speaks_this_protocol => {
                let answer = ClientResponse::Hello(HelloReply {
                    comment_ranges: false,
                    client_7_companion: hello.client_7_companion,
                    durable_retries_v1: false,
                    streams: false,
                    protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
                    hub_version: VERSION.to_string(),
                });
                reply(writer, request.id, ReplyOutcome::Response(answer));
            }
            ClientRequest::Subscribe(subscribe) if args.speaks_this_protocol => {
                let (hub, refused) = followed(subscribe);
                let subscribed = ClientResponse::Subscribed(subscriptions::Subscribed { refused });
                reply(writer, request.id, ReplyOutcome::Response(subscribed));
                if let Some(subscription_id) = hub {
                    let listed = Listed::Hub(Box::default());
                    send(writer, &HubFrame::Listed { subscription_id, listed });
                }
            }

            ClientRequest::AgentList if args.speaks_this_protocol => {
                let agents = ClientResponse::Agents(admin::Agents { agents: Vec::new() });
                reply(writer, request.id, ReplyOutcome::Response(agents));
            }
            ClientRequest::ClientInUse(_) if args.speaks_this_protocol => {
                reply(writer, request.id, ReplyOutcome::Response(ClientResponse::Ok));
            }
            ClientRequest::HubStatus if args.speaks_this_protocol => {
                reply(writer, request.id, ReplyOutcome::Response(ClientResponse::HubStatus(status(args, paths))));
            }
            ClientRequest::HubShutdown if args.speaks_this_protocol => stop(writer, request.id, paths),
            _ => {
                let refused = ApiError::new(ErrorCode::VersionMismatch, "this hub is from before a real break");
                reply(writer, request.id, ReplyOutcome::Error(refused));
                return;
            }
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace the stand-in looks again whether the setup scripts a test said are running have ended"
)]
fn restart(args: &Args, paths: &Paths) {
    if args.pending_prompt || args.requests > 0 {
        return;
    }
    while !args.setups_end_as_it_restarts && written(paths, SETUPS, args.setups) > 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(paths.data_dir.join(RESTARTED), "").unwrap();
    go(paths);
}

fn stop(writer: &UnixStream, id: u64, paths: &Paths) -> ! {
    reply(writer, id, ReplyOutcome::Response(ClientResponse::Ok));
    go(paths);
}

static LOCK: OnceLock<std::fs::File> = OnceLock::new();

struct Application {
    args: Arc<Args>,
    paths: Arc<Paths>,
}

impl Hub for Application {
    fn status(&self, _: Context) -> impl Future<Output = rrpc::Result<Feed<Status, Status>>> {
        let mut reading = status(&self.args, &self.paths);
        reading.requests = reading.requests.saturating_sub(1);
        ready(Ok(Feed::new(Status { through: Rev::default(), reading, takes_workspace_ids: false }, 0)))
    }

    fn restart(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        let (args, paths) = (self.args.clone(), self.paths.clone());
        std::thread::spawn(move || restart(&args, &paths));
        ready(cx.reply(()))
    }

    fn shutdown(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        let paths = self.paths.clone();
        std::thread::spawn(move || go(&paths));
        ready(cx.reply(()))
    }

    fn system_permissions(
        &self,
        _: Context,
    ) -> impl Future<Output = rrpc::Result<Feed<LastSystemPermissions, LastSystemPermissions>>> {
        ready(Err(Error::Unsupported))
    }

    fn refresh_system_permissions(&self, _: Context) -> impl Future<Output = HandlerResult<()>> {
        ready(Err(Error::Unsupported))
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
        std::thread::spawn(move || serve(&stream, &args, &paths));
    }
}

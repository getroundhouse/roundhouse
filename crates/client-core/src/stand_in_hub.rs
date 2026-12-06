#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::CLIENT_PROTOCOL_VERSION;
use protocol::client::subscriptions::{Follow, Refused, Subscribe, Subscribed};
use protocol::client::{
    ApiError, ClientFrame, ClientRequest, ClientResponse, ErrorCode, HelloReply, HubFrame, ReplyOutcome,
};
use protocol::frame;

use crate::{Connection, Ends, Introduction, Transport};

pub enum Does {
    Answers(Box<ReplyOutcome>),
    AnswersThen(Box<ReplyOutcome>, Vec<HubFrame>),
    /// Does the boxed `Does` once the receiver is sent something, on another thread, so later requests aren't held up.
    After(flume::Receiver<()>, Box<Does>),
    Writes(String),
    Nothing,
    HangsUp,
}

pub struct StandIn {
    hello: ReplyOutcome,
    every_connection: bool,
}

impl Default for StandIn {
    fn default() -> Self {
        Self::of_build("a")
    }
}

impl StandIn {
    pub fn of_build(build: &str) -> Self {
        let hello = HelloReply { protocol_version: CLIENT_PROTOCOL_VERSION, hub_version: build.into() };
        Self::greeting(ClientResponse::Hello(hello))
    }

    pub fn greeting(hello: ClientResponse) -> Self {
        Self { hello: ReplyOutcome::Response(hello), every_connection: false }
    }

    pub fn refusing_hello(refused: ApiError) -> Self {
        Self { hello: ReplyOutcome::Error(refused), every_connection: false }
    }

    /// Serves every connection, rather than only the first. What it's told to do with a request is done for one
    /// connection at a time.
    #[must_use]
    pub fn to_every_connection(self) -> Self {
        Self { every_connection: true, ..self }
    }

    /// Sends each request, hellos too, to the receiver it returns, which nothing need read.
    pub fn listen(
        self,
        socket: &Path,
        does: impl FnMut(ClientRequest) -> Does + Send + 'static,
    ) -> flume::Receiver<ClientRequest> {
        let listener = UnixListener::bind(socket).unwrap();
        let (asked, heard) = flume::unbounded();
        let hub = Arc::new(Hub { hello: self.hello, does: Mutex::new(Box::new(does)), asked });
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let hub = hub.clone();
                if !self.every_connection {
                    return hub.serve(stream.unwrap());
                }
                std::thread::spawn(move || hub.serve(stream.unwrap()));
            }
        });
        heard
    }
}

/// Refuses no start, then sends the frames `then` makes of each start's subscription ID and follow.
pub fn subscribed(subscribe: &Subscribe, then: impl Fn(u64, &Follow) -> Vec<HubFrame>) -> Does {
    let frames = subscribe.start.iter().flat_map(|start| then(start.subscription_id, &start.follow)).collect();
    Does::AnswersThen(Box::new(ReplyOutcome::Response(ClientResponse::Subscribed(Subscribed::default()))), frames)
}

/// Refuses every start a `Subscribe` asks for, and any other request whole.
pub fn refusing_every_start(request: &ClientRequest, code: ErrorCode, message: &str) -> ReplyOutcome {
    let ClientRequest::Subscribe(subscribe) = request else {
        return ReplyOutcome::Error(ApiError::new(code, message));
    };
    let refused = (subscribe.start.iter())
        .map(|start| Refused { subscription_id: start.subscription_id, error: ApiError::new(code, message) })
        .collect();
    ReplyOutcome::Response(ClientResponse::Subscribed(Subscribed { refused }))
}

pub fn stops(request: &ClientRequest) -> bool {
    matches!(request, ClientRequest::Subscribe(subscribe) if subscribe.start.is_empty() && !subscribe.stop.is_empty())
}

/// How many starts each `Subscribe` that starts any asks for. Drains `heard`.
pub fn starts(heard: &flume::Receiver<ClientRequest>) -> Vec<usize> {
    let started = heard.drain().filter_map(|request| {
        let ClientRequest::Subscribe(subscribe) = request else { return None };
        (!subscribe.start.is_empty()).then_some(subscribe.start.len())
    });
    started.collect()
}

pub fn connect(socket: &Path, does: impl FnMut(ClientRequest) -> Does + Send + 'static) -> Connection {
    listen(socket, does);
    connect_at(socket, "test").unwrap()
}

/// A connection to a stand-in listening at `socket`, before it's said hello. A test that isn't about how a client finds
/// its hub reaches a stand-in this way, without the endpoint a client dials.
///
/// # Errors
///
/// If nothing listens there.
pub fn open_at(socket: &Path) -> crate::Result<Connection> {
    let stream = UnixStream::connect(socket)?;
    Connection::over(Transport::new(stream.try_clone()?, stream.try_clone()?, Stream(stream)))
}

/// Says hello on a connection [`open_at`] makes.
///
/// # Errors
///
/// If nothing listens there, or it refuses the hello.
pub fn connect_at(socket: &Path, introduction: impl Into<Introduction>) -> crate::Result<Connection> {
    let connection = open_at(socket)?;
    connection.hello(introduction.into())?;
    Ok(connection)
}

/// Shut down to end the connection, as a hub's going does.
struct Stream(UnixStream);

impl Ends for Stream {
    fn end(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }

    fn on_this_machine(&self) -> bool {
        true
    }
}

/// Serves only the first client to connect.
pub fn listen(
    socket: &Path,
    does: impl FnMut(ClientRequest) -> Does + Send + 'static,
) -> flume::Receiver<ClientRequest> {
    StandIn::default().listen(socket, does)
}

struct Hub {
    hello: ReplyOutcome,
    does: Mutex<Box<dyn FnMut(ClientRequest) -> Does + Send>>,
    asked: flume::Sender<ClientRequest>,
}

impl Hub {
    fn serve(&self, stream: UnixStream) {
        let writer = Arc::new(Mutex::new(stream.try_clone().unwrap()));
        for line in BufReader::new(stream).lines().map_while(std::result::Result::ok) {
            let ClientFrame { id, request } = frame::decode(line.as_bytes()).unwrap();
            // Nobody may be listening, for a stand-in whose requests a test doesn't look at.
            let _ = self.asked.send(request.clone());
            let does = if matches!(request, ClientRequest::Hello(_)) {
                Does::Answers(Box::new(self.hello.clone()))
            } else {
                (self.does.lock())(request)
            };
            if !does_it(&writer, id, does) {
                // At once, though a request waiting with `Does::After` still holds the connection.
                let _ = writer.lock().shutdown(std::net::Shutdown::Both);
                return;
            }
        }
    }
}

/// False once the client has gone, or the stand-in has hung up on it.
fn does_it(writer: &Arc<Mutex<UnixStream>>, id: u64, does: Does) -> bool {
    let sent = |frames: &[HubFrame]| {
        // One write at a time, so what's sent after a reply follows it, though another thread writes too.
        let mut writer = writer.lock();
        frames.iter().all(|frame| writer.write_all(&frame::encode(frame).unwrap()).is_ok())
    };
    match does {
        Does::Answers(outcome) => sent(&[HubFrame::Reply { id, outcome: *outcome }]),
        Does::AnswersThen(outcome, then) => {
            let mut frames = vec![HubFrame::Reply { id, outcome: *outcome }];
            frames.extend(then);
            sent(&frames)
        }
        Does::After(until, then) => {
            let writer = writer.clone();
            std::thread::spawn(move || {
                if until.recv().is_ok() && !does_it(&writer, id, *then) {
                    let _ = writer.lock().shutdown(std::net::Shutdown::Both);
                }
            });
            true
        }
        Does::Writes(line) => writer.lock().write_all(format!("{line}\n").as_bytes()).is_ok(),
        Does::Nothing => true,
        Does::HangsUp => false,
    }
}

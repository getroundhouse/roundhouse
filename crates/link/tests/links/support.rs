//! A small protocol between a hub and a worker, its form on the wire, which is a line of JSON for each frame, and the
//! connections a test makes between two links.

use std::io;
use std::time::Duration;

use link::{
    Arrivals, CallId, Ended, Frame, Link, MustArrive, Number, Numbering, OnlyReads, Reads, Request, Stamp, Unread,
    Writes,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::task::JoinHandle;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ToWorker {
    SetupWorkspace { path: String },
    Prompt { seq: u32 },
    SetupLog { path: String },
    GitCredentialSet { credential: String },
    WatchTerminal,
    PullRequestIs { number: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ToHub {
    SetupDone { code: i32 },
    PromptTaken { seq: u32 },
    SetupLogIs { text: String },
    AgentEvent { seq: u32 },
    AgentDelta { text: String },
    AgentTail { text: String },
    TerminalPicture { rows: u32 },
    PullRequest,
    Unsupported,
}

pub(crate) type HubLink = Link<ToWorker, ToHub>;
pub(crate) type WorkerLink = Link<ToHub, ToWorker>;

pub(crate) struct SetupWorkspace {
    pub(crate) path: &'static str,
}

impl Request<ToWorker, ToHub> for SetupWorkspace {
    type Reply = i32;

    fn into_message(self) -> ToWorker {
        ToWorker::SetupWorkspace { path: self.path.to_owned() }
    }

    fn reply(answer: ToHub) -> Result<i32, ToHub> {
        if let ToHub::SetupDone { code } = answer { Ok(code) } else { Err(answer) }
    }
}

impl MustArrive for SetupWorkspace {}

pub(crate) struct Prompt {
    pub(crate) seq: u32,
}

impl Request<ToWorker, ToHub> for Prompt {
    type Reply = u32;

    fn into_message(self) -> ToWorker {
        ToWorker::Prompt { seq: self.seq }
    }

    fn reply(answer: ToHub) -> Result<u32, ToHub> {
        if let ToHub::PromptTaken { seq } = answer { Ok(seq) } else { Err(answer) }
    }
}

impl MustArrive for Prompt {}

pub(crate) struct SetupLog {
    pub(crate) path: &'static str,
}

impl Request<ToWorker, ToHub> for SetupLog {
    type Reply = String;

    fn into_message(self) -> ToWorker {
        ToWorker::SetupLog { path: self.path.to_owned() }
    }

    fn reply(answer: ToHub) -> Result<String, ToHub> {
        if let ToHub::SetupLogIs { text } = answer { Ok(text) } else { Err(answer) }
    }
}

impl OnlyReads for SetupLog {}

/// What a worker asks its hub: which pull request its workspace has.
pub(crate) struct PullRequest;

impl Request<ToHub, ToWorker> for PullRequest {
    type Reply = u32;

    fn into_message(self) -> ToHub {
        ToHub::PullRequest
    }

    fn reply(answer: ToWorker) -> Result<u32, ToWorker> {
        if let ToWorker::PullRequestIs { number } = answer { Ok(number) } else { Err(answer) }
    }
}

impl MustArrive for PullRequest {}

pub(crate) fn hub(numbering: u64) -> (HubLink, Arrivals<ToWorker, ToHub>) {
    Link::new(Numbering::new(numbering))
}

pub(crate) fn worker(numbering: u64) -> (WorkerLink, Arrivals<ToHub, ToWorker>) {
    Link::new(Numbering::new(numbering))
}

/// A frame as a line of JSON, its message apart from the rest, so a line whose message this build can't read still
/// says what it is.
#[derive(Serialize, Deserialize)]
enum Line {
    Hello { reached: Option<(u64, u64)> },
    Delivered { stamp: (u64, u64), asks: bool, answers: Option<(u64, u64)>, message: Value },
    Reached((u64, u64)),
    Call { id: u64, message: Value },
    Reply { id: u64, message: Value },
    Said(Value),
}

fn on_wire(stamp: Stamp) -> (u64, u64) {
    (stamp.numbering.get(), stamp.number.get())
}

fn off_wire((numbering, number): (u64, u64)) -> Stamp {
    Stamp { numbering: Numbering::new(numbering), number: Number::new(number) }
}

pub(crate) struct Reader(BufReader<ReadHalf<DuplexStream>>);
pub(crate) struct Writer(WriteHalf<DuplexStream>);

/// One end of a connection, as a link is given it.
pub(crate) fn halves(stream: DuplexStream) -> (Reader, Writer) {
    let (reader, writer) = tokio::io::split(stream);
    (Reader(BufReader::new(reader)), Writer(writer))
}

impl<In: DeserializeOwned + Send> Reads<In> for Reader {
    async fn read(&mut self) -> io::Result<Option<Frame<Result<In, Unread>>>> {
        let mut line = String::new();
        if self.0.read_line(&mut line).await? == 0 {
            return Ok(None);
        }
        let frame = match serde_json::from_str(&line)? {
            Line::Hello { reached } => Frame::Hello { reached: reached.map(off_wire) },
            Line::Delivered { stamp, asks, answers, message } => {
                Frame::Delivered { stamp: off_wire(stamp), asks, answers: answers.map(off_wire), message }
            }
            Line::Reached(reached) => Frame::Reached(off_wire(reached)),
            Line::Call { id, message } => Frame::Call { id: CallId::new(id), message },
            Line::Reply { id, message } => Frame::Reply { id: CallId::new(id), message },
            Line::Said(message) => Frame::Said(message),
        };
        Ok(Some(frame.map(|message| serde_json::from_value(message).map_err(|e| Unread(e.to_string())))))
    }
}

impl<Out: Serialize + Sync> Writes<Out> for Writer {
    async fn write(&mut self, frame: &Frame<Out>) -> io::Result<()> {
        let value = |message: &Out| serde_json::to_value(message).map_err(io::Error::other);
        let line = match frame {
            Frame::Hello { reached } => Line::Hello { reached: reached.map(on_wire) },
            Frame::Delivered { stamp, asks, answers, message } => Line::Delivered {
                stamp: on_wire(*stamp),
                asks: *asks,
                answers: answers.map(on_wire),
                message: value(message)?,
            },
            Frame::Reached(reached) => Line::Reached(on_wire(*reached)),
            Frame::Call { id, message } => Line::Call { id: id.get(), message: value(message)? },
            Frame::Reply { id, message } => Line::Reply { id: id.get(), message: value(message)? },
            Frame::Said(message) => Line::Said(value(message)?),
        };
        let mut line = serde_json::to_vec(&line)?;
        line.push(b'\n');
        self.0.write_all(&line).await
    }
}

/// A connection between a hub's link and a worker's, each carried on a task of its own.
pub(crate) struct Connected {
    pub(crate) hub: JoinHandle<Ended>,
    pub(crate) worker: JoinHandle<Ended>,
}

pub(crate) fn connect(hub: &HubLink, worker: &WorkerLink) -> Connected {
    let (hubs, workers) = tokio::io::duplex(64 * 1024);
    Connected { hub: carry(hub, hubs), worker: carry(worker, workers) }
}

/// Carries `link` on one end of a connection, on a task of its own.
pub(crate) fn carry<Out, In>(link: &Link<Out, In>, stream: DuplexStream) -> JoinHandle<Ended>
where
    Out: Clone + Serialize + Send + Sync + 'static,
    In: DeserializeOwned + Send + 'static,
{
    let (link, (reader, writer)) = (link.clone(), halves(stream));
    tokio::spawn(async move { link.carry(reader, writer).await })
}

impl Connected {
    /// The connection drops: neither end carries it any more, which each has been told by the time this returns.
    pub(crate) async fn dropped(self) {
        self.hub.abort();
        self.worker.abort();
        let _ = (self.hub.await, self.worker.await);
    }
}

/// What `wait` gives, which a test that's right gets at once.
pub(crate) async fn soon<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), wait).await.expect("it came within ten seconds")
}

/// Waits until `holds`, letting the links' tasks run meanwhile.
pub(crate) async fn until(mut holds: impl FnMut() -> bool) {
    soon(async {
        while !holds() {
            tokio::task::yield_now().await;
        }
    })
    .await;
}

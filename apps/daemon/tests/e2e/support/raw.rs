use std::io::{BufRead as _, BufReader, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use protocol::client::subscriptions::{Subject, Subscribe, Subscription};
use protocol::client::{ClientRequest, ClientResponse, HUB_SPEAKS, Hello, HubFrame, HubNotice, ReplyOutcome};
use protocol::model::{ChangeSummary, Observation, Observed};

use super::{TIMEOUT, TestDaemon};

/// A connection to the test daemon's hub that writes the protocol's lines as they're given, as a client of another
/// version would, and reads what the hub sends a frame at a time.
pub(crate) struct RawConnection {
    writer: Box<dyn Write + Send>,
    /// Each frame the hub sends, as a thread reads it, which ends once the hub closes the connection.
    frames: mpsc::Receiver<HubFrame>,
    _open: client_core::Open,
    /// What the hub has sent but replies, in order.
    pub(crate) sent: Vec<HubFrame>,
}

impl RawConnection {
    pub(crate) fn open(daemon: &TestDaemon) -> Self {
        let (reader, writer, open) = local_hub::dial(daemon.runtime(), &daemon.paths()).unwrap().into_parts();
        Self { writer, frames: read_frames(reader), _open: open, sent: Vec::new() }
    }

    pub(crate) fn ask(&mut self, id: u64, request: &str) -> ReplyOutcome {
        self.ask_unless_closed(id, request)
            .unwrap_or_else(|| panic!("the hub closed the connection before replying to {id}"))
    }

    pub(crate) fn call(&mut self, id: u64, request: &ClientRequest) -> ReplyOutcome {
        self.ask(id, &serde_json::to_string(request).unwrap())
    }

    /// `None` if the hub closes the connection before it replies. Keeps in `sent` whatever else the hub sends first.
    pub(crate) fn ask_unless_closed(&mut self, id: u64, request: &str) -> Option<ReplyOutcome> {
        writeln!(self.writer, r#"{{"id":{id},"request":{request}}}"#).unwrap();
        loop {
            match self.next()? {
                HubFrame::Reply { id: answered, outcome } if answered == id => return Some(outcome),
                frame => self.sent.push(frame),
            }
        }
    }

    pub(crate) fn until(&mut self, what: &str, done: impl Fn(&[HubFrame]) -> bool) {
        while !done(&self.sent) {
            let frame = self.next().unwrap_or_else(|| panic!("the hub closed the connection waiting for {what}"));
            self.sent.push(frame);
        }
    }

    /// What the hub sends until it has sent nothing for `bound`.
    pub(crate) fn within(&mut self, bound: Duration) -> &[HubFrame] {
        let before = self.sent.len();
        while let Ok(frame) = self.frames.recv_timeout(bound) {
            self.sent.push(frame);
        }
        &self.sent[before..]
    }

    /// The next frame the hub sends, or `None` once it has closed the connection.
    fn next(&mut self) -> Option<HubFrame> {
        match self.frames.recv_timeout(TIMEOUT) {
            Ok(frame) => Some(frame),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => panic!("the hub sent nothing within {TIMEOUT:?}"),
        }
    }
}

/// Each frame `reader` gives, from a thread that reads it until the hub closes the connection.
pub(crate) fn read_frames(reader: impl std::io::Read + Send + 'static) -> mpsc::Receiver<HubFrame> {
    let (frames, read) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            if frames.send(protocol::frame::decode(line.as_bytes()).unwrap()).is_err() {
                return;
            }
        }
    });
    read
}

pub(crate) fn following(daemon: &TestDaemon, subjects: Vec<Subject>) -> RawConnection {
    let mut connection = RawConnection::open(daemon);
    let hello = Hello {
        client_7_companion: false,
        durable_retries_v1: false,
        streams: false,
        protocol_version: HUB_SPEAKS.newest,
        client: "following".into(),
        oldest_protocol_version: None,
        device: None,
    };
    let greeted = connection.call(0, &ClientRequest::Hello(hello));
    assert!(matches!(greeted, ReplyOutcome::Response(ClientResponse::Hello(_))), "{greeted:?}");
    let start =
        (1..).zip(subjects).map(|(subscription_id, subject)| Subscription::new(subscription_id, subject)).collect();
    let subscribed = connection.call(1, &ClientRequest::Subscribe(Subscribe { stop: Vec::new(), start }));
    assert!(matches!(subscribed, ReplyOutcome::Response(ClientResponse::Subscribed(_))), "{subscribed:?}");
    connection
}

pub(crate) fn changes_in(frame: &HubFrame) -> Option<&Observed<ChangeSummary>> {
    let HubFrame::Notice { notice: HubNotice::Observation(Observation::WorkspaceChanges { changes, .. }), .. } = frame
    else {
        return None;
    };
    Some(changes)
}

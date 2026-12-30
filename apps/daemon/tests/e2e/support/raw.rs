use std::io::{BufRead as _, BufReader, Write};
use std::sync::mpsc;

use protocol::client::{HubFrame, ReplyOutcome};

use super::{TIMEOUT, TestDaemon};

/// A connection to the test daemon's hub that writes the protocol's lines as they're given, as a client of another
/// version would, and reads what the hub sends a frame at a time.
pub(crate) struct RawConnection {
    writer: Box<dyn Write + Send>,
    /// Each frame the hub sends, as a thread reads it, which ends once the hub closes the connection.
    frames: mpsc::Receiver<HubFrame>,
    _open: client_core::Open,
}

impl RawConnection {
    pub(crate) fn open(daemon: &TestDaemon) -> Self {
        let (reader, writer, open) = local_hub::dial(daemon.runtime(), &daemon.paths()).unwrap().into_parts();
        Self { writer, frames: read_frames(reader), _open: open }
    }

    pub(crate) fn ask(&mut self, id: u64, request: &str) -> ReplyOutcome {
        writeln!(self.writer, r#"{{"id":{id},"request":{request}}}"#).unwrap();
        let frame = self.frames.recv_timeout(TIMEOUT).expect("the hub to reply");
        let HubFrame::Reply { id: answered, outcome } = frame else { panic!("unexpected frame {frame:?}") };
        assert_eq!(answered, id);
        outcome
    }
}

/// Each frame `reader` gives, from a thread that reads it until the hub closes the connection.
fn read_frames(reader: impl std::io::Read + Send + 'static) -> mpsc::Receiver<HubFrame> {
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

use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use url::form_urlencoded;

use super::listening::Ended;
use super::page::{self, Status};

/// How long a read waits, so a connection that sends nothing doesn't keep its thread for long.
const READ_LIMIT: Duration = Duration::from_secs(10);

/// A browser's address and headers fit in it many times over.
const LONGEST_HEAD: usize = 16 * 1024;

protocol::tokens!(
    /// It can hold a code that's as good as a login.
    Query,
);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) path: String,
    pub(crate) query: Query,
}

pub(crate) enum Answer<H> {
    /// The listener goes on.
    Page(Status, String),
    /// What was listened for, which ends the listener. `late` is the page once the listener has ended already.
    Heard { heard: H, taken: String, late: String },
}

impl<H> Answer<H> {
    pub(crate) fn nothing_here() -> Self {
        Answer::Page(Status::NotFound, page::nothing_here())
    }
}

pub(super) type Answers<H> = Box<dyn Fn(&Asked) -> Answer<H> + Send + Sync>;

pub(super) struct Serving<H> {
    pub(super) answers: Answers<H>,
    /// It heard what it listened for, it was let go of, or its limit passed.
    pub(super) ended: AtomicBool,
    pub(super) heard: flume::Sender<Ended<H>>,
    pub(super) stop: flume::Sender<()>,
}

impl<H> Serving<H> {
    pub(super) fn answer(&self, mut stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(READ_LIMIT));
        let Some(line) = request_line(&mut stream) else { return };
        let answer = Asked::of(&line).map_or_else(Answer::nothing_here, |asked| (self.answers)(&asked));
        let answered = self.answered(answer);
        let _ = stream.write_all(answered.as_bytes());
        let _ = stream.shutdown(Shutdown::Write);
    }

    fn answered(&self, answer: Answer<H>) -> String {
        match answer {
            Answer::Page(status, page) => page::answer(status, &page),
            Answer::Heard { late, .. } if self.ended.swap(true, Ordering::SeqCst) => page::answer(Status::Gone, &late),
            Answer::Heard { heard, taken, .. } => {
                let _ = self.heard.try_send(Ended::Heard(heard));
                let _ = self.stop.try_send(());
                page::answer(Status::Ok, &taken)
            }
        }
    }
}

impl Asked {
    /// Such as `GET /made?code=…&state=… HTTP/1.1`. `None` unless it's a `GET`.
    pub(super) fn of(line: &str) -> Option<Asked> {
        let mut parts = line.split(' ');
        let (Some("GET"), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        if !version.starts_with("HTTP/1.") {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Some(Asked { path: path.to_string(), query: Query::new(query) })
    }
}

impl Query {
    pub(crate) fn has(&self, name: &str) -> bool {
        form_urlencoded::parse(self.as_str().as_bytes()).any(|(named, _)| named == name)
    }

    /// The value of `name`, as a form's encoding has it, or `None` where the query gives it twice, or not at all.
    pub(crate) fn value(&self, name: &str) -> Option<String> {
        let mut said = form_urlencoded::parse(self.as_str().as_bytes()).filter(|(named, _)| named == name);
        let (_, value) = said.next()?;
        said.next().is_none().then(|| value.into_owned())
    }
}

/// The request's first line, read once its whole head has come, so nothing it sent is left unread when it's closed,
/// which would have the system reset the connection rather than let the browser read the answer. `None` when nothing
/// came in time, or the head is too long.
fn request_line(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut chunk = [0_u8; 1024];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).ok().filter(|read| *read > 0)?;
        head.extend_from_slice(&chunk[..read]);
        if head.len() > LONGEST_HEAD {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&head);
    head.split("\r\n").next().map(str::to_string)
}

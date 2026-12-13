use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc as events, oneshot};
use tracing::{debug, warn};

use super::messages::{Event, Incoming, Refusal, SessionId};

/// Why a command is never sent, if it's one that isn't.
fn never_sent(method: &str, params: &Value) -> Option<&'static str> {
    match method {
        // It makes the browser report every context a page's scripts run in, which bot checks look for, and
        // `Runtime.evaluate` works without it.
        "Runtime.enable" => Some("a page can tell it was"),
        // Each reads a file of the hub's machine for a page, or loads one by its address.
        "DOM.setFileInputFiles" | "Page.setInterceptFileChooserDialog" | "Network.loadNetworkResource" | "IO.read" => {
            Some("it reads files of the hub's machine")
        }
        "Input.dispatchDragEvent" if !params["data"]["files"].as_array().is_none_or(Vec::is_empty) => {
            Some("it reads files of the hub's machine")
        }
        // A context's downloads are refused, so a page can't write to the hub's disk.
        "Browser.setDownloadBehavior" | "Page.setDownloadBehavior" if params["behavior"] != "deny" => {
            Some("it lets a page write to the hub's disk")
        }
        _ => None,
    }
}

/// Far more than any message, such as a screenshot of a whole page, so a browser gone wrong can't fill memory. Chrome
/// takes up to 100 MB the other way.
const LONGEST_MESSAGE_BYTES: usize = 256 * 1024 * 1024;

const READ_BYTES: usize = 64 * 1024;

/// What the browser says unasked, in the order it says it. Nothing holds it back, so whoever has it reads it.
pub type Events = events::UnboundedReceiver<Event>;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("the browser refused {method}: {message} ({code})")]
    Refused { method: String, code: i64, message: String },
    #[error("the browser didn't answer {method} within {limit:?}")]
    TimedOut { method: String, limit: Duration },
    /// The browser has gone, or its pipe has, or the tab a command went to.
    #[error("the browser's pipe is closed")]
    Closed,
    #[error("{method} is never sent, since {why}")]
    NeverSent { method: String, why: &'static str },
    #[error("the browser answered {method} without what it answers with")]
    Unexpected { method: String },
    /// The tab's page has a dialog open, or opened one first, which holds the page until it's answered, so nothing run
    /// in it answers meanwhile.
    #[error("a dialog holds the page until it's answered")]
    DialogOpen,
}

impl CommandError {
    /// Chrome uses the same server error code for unrelated refusals. Only this reply says
    /// the document being evaluated went away, and it doesn't say whether the tab survived.
    pub(crate) fn navigated_or_closed(&self) -> bool {
        matches!(self, Self::Refused { method, code: -32000, message }
            if method == "Runtime.evaluate" && message == "Inspected target navigated or closed")
    }
}

/// A client of Chrome's debugging protocol over its pipe, where each message is JSON ended by a NUL. Every target's
/// session shares it, flattened, with the session's ID on each command and event.
pub struct Client {
    pending: Arc<Mutex<Pending>>,
    to_browser: mpsc::Sender<Vec<u8>>,
    next_id: AtomicU64,
}

/// Once closed, nothing more waits.
struct Pending {
    open: bool,
    waiting: HashMap<u64, oneshot::Sender<Result<Value, Refusal>>>,
}

impl Client {
    /// Reads and writes on two threads, since a pipe can't be read without blocking on every platform. Once
    /// this is dropped, the browser's pipe is closed, which ends Chrome.
    pub fn over(from_browser: impl Read + Send + 'static, to_browser: impl Write + Send + 'static) -> (Self, Events) {
        let pending = Arc::new(Mutex::new(Pending { open: true, waiting: HashMap::new() }));
        let (events_in, events_out) = events::unbounded_channel();
        let (commands_in, commands_out) = mpsc::channel();
        let reading = Arc::clone(&pending);
        std::thread::spawn(move || {
            read(from_browser, &reading, &events_in);
            let mut pending = reading.lock();
            pending.open = false;
            pending.waiting.clear();
        });
        std::thread::spawn(move || write(to_browser, &commands_out));
        (Self { pending, to_browser: commands_in, next_id: AtomicU64::new(1) }, events_out)
    }

    /// Sends `method` to the browser, or to `session`, and returns what it answered, or fails once `limit` passes.
    pub async fn send(
        &self,
        method: &str,
        params: Value,
        session: Option<&SessionId>,
        limit: Duration,
    ) -> Result<Value, CommandError> {
        if let Some(why) = never_sent(method, &params) {
            return Err(CommandError::NeverSent { method: method.to_string(), why });
        }
        self.send_even_if_never_sent(method, params, session, limit).await
    }

    /// For a test that shows what a command [`Client::send`] never sends would do, as a download into a folder does.
    #[cfg(any(test, feature = "testing"))]
    pub async fn send_for_a_test(
        &self,
        method: &str,
        params: Value,
        session: Option<&SessionId>,
        limit: Duration,
    ) -> Result<Value, CommandError> {
        self.send_even_if_never_sent(method, params, session, limit).await
    }

    async fn send_even_if_never_sent(
        &self,
        method: &str,
        params: Value,
        session: Option<&SessionId>,
        limit: Duration,
    ) -> Result<Value, CommandError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (answered, answer) = oneshot::channel();
        {
            let mut pending = self.pending.lock();
            if !pending.open {
                return Err(CommandError::Closed);
            }
            pending.waiting.insert(id, answered);
        }
        let mut command = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            command["sessionId"] = json!(session);
        }
        let mut message = command.to_string().into_bytes();
        message.push(0);
        if self.to_browser.send(message).is_err() {
            self.pending.lock().waiting.remove(&id);
            return Err(CommandError::Closed);
        }
        match tokio::time::timeout(limit, answer).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(Refusal { code, message }))) => {
                Err(CommandError::Refused { method: method.to_string(), code, message })
            }
            Ok(Err(_)) => Err(CommandError::Closed),
            Err(_) => {
                self.pending.lock().waiting.remove(&id);
                Err(CommandError::TimedOut { method: method.to_string(), limit })
            }
        }
    }
}

/// Until the pipe ends, or the browser sends what can't be a message.
fn read(mut from_browser: impl Read, pending: &Mutex<Pending>, events: &events::UnboundedSender<Event>) {
    let (mut buffer, mut chunk, mut searched) = (Vec::new(), vec![0; READ_BYTES], 0);
    loop {
        let read = match from_browser.read(&mut chunk) {
            Ok(0) => return,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                debug!(name: "browser.pipe.unread", %error, "Couldn't read the browser's pipe");
                return;
            }
        };
        buffer.extend_from_slice(&chunk[..read]);
        let mut start = 0;
        while let Some(end) = buffer[searched..].iter().position(|byte| *byte == 0).map(|at| searched + at) {
            take(&buffer[start..end], pending, events);
            (start, searched) = (end + 1, end + 1);
        }
        buffer.drain(..start);
        searched = buffer.len();
        if buffer.len() > LONGEST_MESSAGE_BYTES {
            warn!(name: "browser.message.too_long", bytes = buffer.len(), "The browser sent a message too long to read");
            return;
        }
    }
}

fn take(message: &[u8], pending: &Mutex<Pending>, events: &events::UnboundedSender<Event>) {
    let incoming = match serde_json::from_slice::<Incoming>(message) {
        Ok(incoming) => incoming,
        Err(error) => {
            warn!(name: "browser.message.unreadable", %error, "The browser sent a message that isn't one");
            return;
        }
    };
    match (incoming.id, incoming.method) {
        (Some(id), _) => {
            let answer = match incoming.error {
                Some(refusal) => Err(refusal),
                None => Ok(incoming.result.unwrap_or(Value::Null)),
            };
            // One whose sender gave up waiting is dropped.
            if let Some(answered) = pending.lock().waiting.remove(&id) {
                let _ = answered.send(answer);
            }
        }
        (None, Some(method)) => {
            // Nobody listening is fine.
            let _ = events.send(Event { method, params: incoming.params, session: incoming.session });
        }
        (None, None) => {
            warn!(name: "browser.message.unreadable", "The browser sent a message that's neither a reply nor an event");
        }
    }
}

fn write(mut to_browser: impl Write, commands: &mpsc::Receiver<Vec<u8>>) {
    for command in commands {
        if let Err(error) = to_browser.write_all(&command) {
            debug!(name: "browser.pipe.unwritten", %error, "Couldn't write to the browser's pipe");
            return;
        }
    }
}

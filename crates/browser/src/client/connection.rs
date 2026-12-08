use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc as events, oneshot};
use tracing::{debug, warn};

use super::messages::{Event, Incoming, Refusal, SessionId};

/// Commands a page can tell were sent, so none is. `Runtime.enable` makes the browser report every context a page's
/// scripts run in, which bot checks look for, and `Runtime.evaluate` works without it.
const NEVER_SENT: [&str; 1] = ["Runtime.enable"];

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
    /// The browser has gone, or its pipe has.
    #[error("the browser's pipe is closed")]
    Closed,
    #[error("{method} is never sent, since a page can tell it was")]
    NeverSent { method: &'static str },
    #[error("the browser answered {method} without what it answers with")]
    Unexpected { method: String },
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
        if let Some(never) = NEVER_SENT.into_iter().find(|never| *never == method) {
            return Err(CommandError::NeverSent { method: never });
        }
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

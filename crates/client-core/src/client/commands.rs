use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::SessionId;

use super::{ClientError, Connection, Lasting, Place, Result};

#[derive(Default)]
pub(super) struct Running {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    count: usize,
    waiting: Vec<flume::Sender<()>>,
}

impl Running {
    fn begin(&self) {
        self.state.lock().count += 1;
    }

    fn end(&self) {
        let waiting = {
            let mut state = self.state.lock();
            state.count = state.count.saturating_sub(1);
            if state.count > 0 {
                return;
            }
            std::mem::take(&mut state.waiting)
        };
        for done in waiting {
            let _ = done.send(());
        }
    }

    fn finished(&self) -> flume::Receiver<()> {
        let (done, finished) = flume::bounded(1);
        let mut state = self.state.lock();
        if state.count == 0 {
            let _ = done.send(());
        } else {
            state.waiting.push(done);
        }
        finished
    }
}

/// Can be waited on after the connection has gone.
#[derive(Clone)]
pub struct Commands(Arc<Running>);

impl Commands {
    pub(crate) fn start<T: Send + 'static>(&self, call: impl FnOnce() -> Result<T> + Send + 'static) -> Reply<T> {
        // Counted before this returns, so a `finished` asked for after it always waits for it.
        self.0.begin();
        Reply::spawn(Some(Ending(self.0.clone())), call)
    }

    /// Hears once no call is under way, at once if none is.
    pub fn finished(&self) -> flume::Receiver<()> {
        self.0.finished()
    }
}

/// Ends a started call however its thread ends, even by panicking, or by never starting, in the count it began in.
struct Ending(Arc<Running>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

pub struct Reply<T>(flume::Receiver<Result<T>>);

impl<T> Reply<T> {
    /// A disposable read can run on its own thread without delaying exit.
    pub(super) fn read(call: impl FnOnce() -> Result<T> + Send + 'static) -> Self
    where
        T: Send + 'static,
    {
        Self::spawn(None, call)
    }

    fn spawn(ending: Option<Ending>, call: impl FnOnce() -> Result<T> + Send + 'static) -> Self
    where
        T: Send + 'static,
    {
        let (reply, replied) = Reply::channel();
        let failed = reply.clone();
        let spawned = std::thread::Builder::new().name("hub-client-call".to_string()).spawn(move || {
            let _ending = ending;
            let _ = reply.send(call());
        });
        if let Err(e) = spawned {
            let _ = failed.send(Err(ClientError::Io(e)));
        }
        replied
    }

    pub(crate) fn channel() -> (flume::Sender<Result<T>>, Self) {
        let (reply, replied) = flume::bounded(1);
        (reply, Self(replied))
    }

    pub(crate) fn now(result: Result<T>) -> Self {
        let (reply, replied) = Self::channel();
        let _ = reply.send(result);
        replied
    }

    /// A call that ended without a reply, which only a panic does, counts as the connection lost.
    pub async fn recv(self) -> Result<T> {
        self.0.recv_async().await.unwrap_or(Err(ClientError::Disconnected))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn wait(self) -> Result<T> {
        self.0.recv().unwrap_or(Err(ClientError::Disconnected))
    }
}

impl Connection {
    /// Returns at once, so the caller never waits on the hub. The call runs to the end whatever the caller does next,
    /// even quitting, and [`Commands::finished`] waits for it.
    pub fn start<T: Send + 'static>(&self, call: impl FnOnce(&Connection) -> Result<T> + Send + 'static) -> Reply<T> {
        let connection = self.clone();
        self.commands().start(move || call(&connection))
    }

    /// Taken now, on the caller's thread, so it's in the order the prompts were written rather than the order their
    /// threads start.
    pub(crate) fn line_up(&self, session_id: &SessionId) -> Place {
        self.lasting().line_up(session_id)
    }

    /// Whether a prompt written in the chat, to send or to queue, or the end of conversation mode, is still on its way.
    pub fn is_sending(&self, session_id: &SessionId) -> bool {
        self.lasting().is_sending(session_id)
    }

    pub fn commands(&self) -> Commands {
        self.lasting().commands()
    }
}

impl Lasting {
    pub(crate) fn is_sending(&self, session_id: &SessionId) -> bool {
        self.lines.holds(session_id)
    }

    pub(crate) fn line_up(&self, session_id: &SessionId) -> Place {
        self.lines.join(session_id)
    }

    pub(crate) fn commands(&self) -> Commands {
        Commands(self.running.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;
    use crate::stand_in_hub::{self, Does};

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn connected(socket: &Path) -> Connection {
        stand_in_hub::connect(socket, |_| Does::Nothing)
    }

    #[test]
    fn finished_answers_at_once_when_nothing_is_under_way() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected(&dir.path().join("hub.sock"));

        assert!(client.commands().finished().try_recv().is_ok());
    }

    #[test]
    fn finished_waits_for_a_call_started_before_it_and_its_reply_arrives() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected(&dir.path().join("hub.sock"));
        let (go, wait) = flume::bounded::<()>(1);

        let reply = client.start(move |_| {
            let _ = wait.recv();
            Ok(5)
        });
        let finished = client.commands().finished();

        assert!(finished.try_recv().is_err(), "the call is still under way");
        go.send(()).unwrap();
        finished.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(reply.0.recv_timeout(TIMEOUT).unwrap().unwrap(), 5);
    }

    #[test]
    fn a_call_that_panics_still_ends_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected(&dir.path().join("hub.sock"));

        let reply = client.start(|_| -> Result<()> { panic!("a bug in the call") });

        client.commands().finished().recv_timeout(TIMEOUT).unwrap();
        assert!(reply.0.recv_timeout(TIMEOUT).is_err(), "no reply, which `recv` reports as the connection lost");
    }
}

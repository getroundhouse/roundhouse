use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::SessionId;

use super::{ClientError, Connection, Lasting, Place, Result};
use crate::{Hub, Round};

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

/// Tracks calls made with [`Connection::start`] across reconnects. [`Connection::drain_commands`] covers
/// rRPC commands already admitted on one connection.
#[derive(Clone)]
pub struct Commands(Arc<Running>);

impl Commands {
    pub(crate) fn start<T: Send + 'static>(&self, call: impl FnOnce() -> Result<T> + Send + 'static) -> Reply<T> {
        self.0.begin();
        Reply::spawn(Some(Ending(self.0.clone())), call)
    }

    /// Signals the first time no calls are running, immediately if already idle. New calls can prolong
    /// the wait, and even a call that panics counts as finished.
    pub fn finished(&self) -> flume::Receiver<()> {
        self.0.finished()
    }

    /// Whether anyone still holds a pending [`Self::finished`] receiver. Quit can also be
    /// waiting for drafts or app tasks, so a pending Quit alone can't show it kept this wait.
    #[cfg(any(test, feature = "testing"))]
    pub fn has_waiter(&self) -> bool {
        self.0.state.lock().waiting.iter().any(|done| !done.is_disconnected())
    }
}

/// Ends a started call however its thread ends, even by panicking, or by never starting, in the count it began in.
struct Ending(Arc<Running>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// Dropping the reply or its [`recv`](Self::recv) future requests cancellation of a scheduled read such as
/// [`Hub::read_part`]. For a blocking read, it only gives up the result.
pub struct Reply<T> {
    answer: flume::Receiver<Result<T>>,
    source: Option<(Hub, Round)>,
    scheduled: Option<super::Scheduled>,
}

impl Hub {
    /// The reply owns the read task on the client runtime. Work already running on the hub may finish.
    pub(super) fn schedule_read<T, F>(&self, read: impl FnOnce(rrpc::Client) -> F) -> Reply<T>
    where
        T: Send + 'static,
        F: Future<Output = rrpc::Result<T>> + Send + 'static,
    {
        let (round, Some(connection)) = self.connection_round() else {
            return Reply::now(Err(rrpc::Error::Disconnected.into()));
        };
        let start = || {
            let application = connection.ready_application()?;
            let request = read(application.rpc.client.clone());
            let (send, mut reply) = Reply::channel();
            reply.source = Some((self.clone(), round));
            reply.scheduled = Some(application.schedule(Box::pin(async move {
                let _ = send.try_send(request.await.map_err(Into::into));
            }))?);
            rrpc::Result::Ok(reply)
        };
        start().unwrap_or_else(|error| Reply::now(Err(error.into())))
    }

    // Use `Hub::send` for new rRPC calls. Remove this adapter when the last blocking read moves off it (#4290).
    /// Runs a blocking read on a separate thread that can outlive the reply. Quit doesn't wait for this thread.
    pub(crate) fn start_read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        let (round, Some(connection)) = self.connection_round() else {
            return Reply::now(Err(rrpc::Error::Disconnected.into()));
        };
        #[cfg(any(test, feature = "testing"))]
        let mut reply = self.reads().start(move || read(&connection));
        #[cfg(not(any(test, feature = "testing")))]
        let mut reply = Reply::without_exit_wait(move || read(&connection));
        reply.source = Some((self.clone(), round));
        reply
    }
}

impl<T> Reply<T> {
    /// Runs on a client thread. Quit can finish while the call is pending.
    pub(crate) fn without_exit_wait(call: impl FnOnce() -> Result<T> + Send + 'static) -> Self
    where
        T: Send + 'static,
    {
        Self::spawn(None, call)
    }

    // Remove this helper once callers of `Commands::start` and `Reply::without_exit_wait` no longer need
    // a thread per call (#4290).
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
        (reply, Self { answer: replied, source: None, scheduled: None })
    }

    pub(crate) fn now(result: Result<T>) -> Self {
        let (reply, replied) = Self::channel();
        let _ = reply.send(result);
        replied
    }

    // Check on delivery, including when the answer waited in the channel across a reconnect.
    fn received(&self, result: std::result::Result<Result<T>, flume::RecvError>) -> Result<T> {
        let result = result.unwrap_or(Err(rrpc::Error::Disconnected.into()));
        if let Some((hub, source)) = &self.source {
            let revoked = result.as_ref().is_err_and(ClientError::is_unauthorized);
            if hub.has_left(*source, revoked) {
                return Err(rrpc::Error::Disconnected.into());
            }
        }
        result
    }

    /// Returns [`rrpc::Error::Disconnected`] if the sender drops without answering. Reads tied to a connection
    /// round also reject buffered answers from earlier rounds with this error.
    pub async fn recv(self) -> Result<T> {
        self.received(self.answer.recv_async().await)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn wait(self) -> Result<T> {
        self.received(self.answer.recv())
    }
}

impl Connection {
    // Remove this adapter as callers migrate (#4290). Use `Connection::send` for new rRPC calls, and
    // `AppTasks::submit` when Quit must also cover preparation or follow-up.
    /// Registers `call` for [`Commands::finished`] before returning. The call runs on a separate thread even if
    /// the caller drops the reply. The thread may submit its RPC later, and Quit can time out before it finishes.
    pub fn start<T: Send + 'static>(&self, call: impl FnOnce(&Connection) -> Result<T> + Send + 'static) -> Reply<T> {
        let connection = self.clone();
        self.commands().start(move || call(&connection))
    }

    /// Taken now, on the caller's thread, so it's in the order the prompts were written rather than the order their
    /// threads start.
    pub(crate) fn line_up(&self, session_id: &SessionId) -> Place {
        self.lasting().line_up(session_id)
    }

    #[cfg(test)]
    pub(crate) fn line_waiters(&self, session_id: &SessionId) -> usize {
        self.lasting().lines.waiters(session_id)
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

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn reads(&self) -> Commands {
        Commands(self.reads.clone())
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn line_waiters(&self, session_id: &SessionId) -> usize {
        self.lines.waiters(session_id)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::client::queries::control_pipe;
    use crate::hub::Kept;
    use crate::stand_in_hub::{self, Does};

    #[test]
    fn a_buffered_read_answer_is_rejected_after_reconnecting_even_if_the_replacement_is_gone() {
        let (first, _) = control_pipe("phone");
        let kept = Arc::new(Kept::new());
        kept.connected(&first);
        kept.set_ready(Some(first.clone()));
        let hub = Hub::of(kept.clone());
        let buffered = |reply: Reply<i32>| {
            waiting::thread::wait("the answer to reach the reply channel", || !reply.answer.is_empty());
            reply
        };
        let success = buffered(hub.start_read(|_| Ok(5)));
        let refused = || buffered(hub.start_read(|_| Err(rrpc::Error::Unauthorized.into())));
        let same_round = refused();
        let old_round = refused();

        first.disconnect();
        kept.set_ready(None);
        assert!(same_round.wait().unwrap_err().is_unauthorized());

        let (next, _) = control_pipe("phone");
        hub.carry_on_to(&next);
        assert!(matches!(success.wait(), Err(ClientError::Rpc(rrpc::Error::Disconnected))));

        next.disconnect();
        kept.set_ready(None);
        assert!(matches!(old_round.wait(), Err(ClientError::Rpc(rrpc::Error::Disconnected))));
    }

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
        drop(client.commands().finished());
        assert!(!client.commands().has_waiter());
        let finished = client.commands().finished();

        assert!(client.commands().has_waiter());
        assert!(finished.try_recv().is_err(), "the call is still under way");
        go.send(()).unwrap();
        finished.recv_timeout(waiting::LIMIT).unwrap();
        assert!(!client.commands().has_waiter());
        assert_eq!(reply.answer.recv_timeout(waiting::LIMIT).unwrap().unwrap(), 5);
    }

    #[test]
    fn a_call_that_panics_still_ends_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let client = connected(&dir.path().join("hub.sock"));

        let reply = client.start(|_| -> Result<()> { panic!("a bug in the call") });

        client.commands().finished().recv_timeout(waiting::LIMIT).unwrap();
        assert!(
            matches!(reply.answer.recv_timeout(waiting::LIMIT), Err(flume::RecvTimeoutError::Disconnected)),
            "no reply, which `recv` reports as the connection lost"
        );
    }
}

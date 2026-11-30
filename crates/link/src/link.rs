//! One end of a link, as whoever sends on it holds it.

use std::marker::PhantomData;
use std::sync::Arc;

use delivery::{Connection, Numbering, Stamp};
use tokio::sync::{mpsc, oneshot};

use crate::arrivals::Arrivals;
use crate::asked::{Delivery, read_as};
use crate::request::{Failed, MustArrive, OnlyReads, Request};
use crate::shared::{QUEUED, Shared};

/// One end of a link between two processes, for as long as this end knows the other. It outlasts connections:
/// [`Link::carry`] runs each one, and what has to arrive waits for the next.
///
/// Which way a request goes is its type's: one that [`MustArrive`] is delivered, and one that [`OnlyReads`] is read.
///
/// ```compile_fail
/// # use link::{Link, MustArrive, OnlyReads, Request};
/// struct SetupLog;
/// impl Request<&'static str, &'static str> for SetupLog {
///     type Reply = &'static str;
///     fn into_message(self) -> &'static str { "the setup log" }
///     fn reply(answer: &'static str) -> Result<Self::Reply, &'static str> { Ok(answer) }
/// }
/// impl OnlyReads for SetupLog {}
///
/// let (worker, _arrivals) = Link::<&'static str, &'static str>::new(delivery::Numbering::new(1));
/// // A request that only reads isn't kept and sent again, so it can't be delivered.
/// let _ = worker.deliver(SetupLog);
/// ```
pub struct Link<Out, In> {
    pub(crate) shared: Arc<Shared<Out, In>>,
}

impl<Out, In> Clone for Link<Out, In> {
    fn clone(&self) -> Self {
        Self { shared: self.shared.clone() }
    }
}

impl<Out: Clone + Send + 'static, In: Send + 'static> Link<Out, In> {
    /// A link that has sent and taken nothing, whose messages are numbered in `numbering`, with the half that takes
    /// what the other end sends. An end that starts again with nothing takes a numbering it hasn't had.
    pub fn new(numbering: Numbering) -> (Self, Arrivals<Out, In>) {
        let (arrivals, arrived) = mpsc::channel(QUEUED);
        (Self { shared: Arc::new(Shared::new(numbering, arrivals)) }, Arrivals { arrived })
    }

    /// Sends a request that has to arrive, to wait on for its reply.
    pub fn deliver<R: Request<Out, In> + MustArrive>(&self, request: R) -> Delivery<Out, In, R> {
        let (waiter, answer) = oneshot::channel();
        let stamp = self.shared.end.lock().ask(request.into_message(), waiter);
        self.shared.to_write.notify_one();
        Delivery { shared: self.shared.clone(), stamp, answer, request: PhantomData }
    }

    /// Sends a message that has to arrive, and asks for no answer. It's kept until the other end is done with it.
    pub fn tell(&self, message: Out) -> Stamp {
        let stamp = self.shared.end.lock().tell(message);
        self.shared.to_write.notify_one();
        stamp
    }

    /// Asks a request that only reads, on the connection there is. It fails at once with none, and with the
    /// connection if that drops first.
    pub async fn read<R: Request<Out, In> + OnlyReads>(&self, request: R) -> Result<R::Reply, Failed<In>> {
        let (waiter, reply) = oneshot::channel();
        if self.shared.end.lock().call(request.into_message(), waiter).is_err() {
            return Err(Failed::Lost);
        }
        self.shared.to_write.notify_one();
        read_as::<Out, In, R>(reply.await)
    }

    /// Says something on the connection there is, after everything sent before it. False with no connection, when
    /// it goes nowhere. It waits for room while more is waiting to be written than a connection is given at once.
    pub async fn say(&self, message: Out) -> bool {
        self.say_on_any(None, message).await
    }

    /// Says something only if the connection there is now is still `connection`, as what's only for whoever asked
    /// for it on that one is.
    pub async fn say_on(&self, connection: Connection, message: Out) -> bool {
        self.say_on_any(Some(connection), message).await
    }

    async fn say_on_any(&self, on: Option<Connection>, message: Out) -> bool {
        loop {
            let room = self.shared.room.notified();
            tokio::pin!(room);
            room.as_mut().enable();
            {
                let mut end = self.shared.end.lock();
                if end.queued() < QUEUED || end.connection().is_none() {
                    let said = match on {
                        Some(connection) => end.say_on(connection, message),
                        None => end.say(message),
                    };
                    drop(end);
                    self.shared.to_write.notify_one();
                    return said;
                }
            }
            room.await;
        }
    }

    /// Holds `message` under `name`, in place of whatever was held there: it's said now, and again first on each
    /// connection that starts, as a setting the other end needs before anything else is.
    pub fn hold(&self, name: impl Into<String>, message: Out) {
        let mut held = self.shared.held.lock();
        held.insert(name.into(), message.clone());
        self.shared.end.lock().say(message);
        drop(held);
        self.shared.to_write.notify_one();
    }

    /// Stops holding what's under `name`, so no later connection starts with it.
    pub fn let_go(&self, name: &str) {
        self.shared.held.lock().remove(name);
    }

    /// Has each connection say what `picture` gives, after everything kept from before it and before anything sent
    /// since, as what the kept messages lead up to is. `picture` is called as a connection starts, and mustn't send
    /// on this link itself.
    pub fn picture(&self, picture: impl Fn() -> Vec<Out> + Send + Sync + 'static) {
        *self.shared.picture.lock() = Some(Box::new(picture));
    }

    /// The connection there is now, for [`Link::say_on`].
    pub fn connection(&self) -> Option<Connection> {
        self.shared.end.lock().connection()
    }

    /// How many messages this end keeps, which the other hasn't said it has, or hasn't answered.
    pub fn kept(&self) -> usize {
        self.shared.end.lock().kept()
    }

    /// The other end is gone for good, with whatever it had. Everything that waited for it fails, and nothing kept
    /// for it is sent to whatever takes its place.
    pub fn gone(&self) {
        self.shared.gone();
    }
}

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Wake, Waker};
use std::time::Duration;

use rrpc::{Domain, Error, encode};
use tokio::sync::mpsc;
use tokio::time::{advance, timeout};

use crate::frame::{Frame, Start};
use crate::tests::{channel, ready_session};
use crate::{Channel, Limits};

const LIMIT: Duration = Duration::from_secs(2);

struct Page;
impl Domain for Page {
    type Key = u64;

    const NAME: &'static str = "page";
}

#[rrpc::service]
trait Drawing {
    #[rpc(timeout = LIMIT, ordering = Page(id))]
    fn draw(id: u64) -> Command<()>;
}

#[rrpc::protocol]
trait Canvas: Drawing {}

// An executor may synchronously submit another call from wake(). Observe whether
// that would block, without ever waiting for a lock held by the waking thread.
struct Probe(Channel, mpsc::UnboundedSender<bool>);

impl Wake for Probe {
    fn wake(self: Arc<Self>) {
        let unlocked = self.0.lanes.try_lock().is_some();
        let _ = self.1.send(unlocked);
    }
}

fn register(pinned: &Channel, future: Pin<&mut impl Future>) -> mpsc::UnboundedReceiver<bool> {
    let (tx, rx) = mpsc::unbounded_channel();
    let waker = Waker::from(Arc::new(Probe(pinned.clone(), tx)));
    assert!(future.poll(&mut Context::from_waker(&waker)).is_pending());
    rx
}

#[tokio::test(start_paused = true)]
async fn ending_a_channel_wakes_connection_readers_and_queued_consumers_after_unlocking() {
    let (transport, _peer) = channel();
    let pinned = Channel::new(transport, Limits::default());
    let session = ready_session(Canvas::spec(), &pinned);
    let client = DrawingClient::new(session.client());
    let mut pending = client.draw(9).enqueue().unwrap();
    let mut consumer = register(&pinned, Pin::new(&mut pending));
    let mut connection = pinned.connection.subscribe();
    let mut changed = std::pin::pin!(connection.changed());
    let mut reader = register(&pinned, changed.as_mut());

    pinned.end(Error::Disconnected);
    let wakes = (reader.try_recv(), consumer.try_recv());
    assert_eq!(wakes, (Ok(true), Ok(true)));
    assert_eq!(pending.await, Err(Error::Disconnected));
    changed.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn completion_expiry_and_fencing_wake_consumers_after_unlocking() {
    for outcome in [Ok(()), Err(Error::Timeout), Err(Error::Disconnected), Err(Error::Malformed)] {
        let (transport, mut peer) = channel();
        let pinned = Channel::new(transport, Limits::default());
        let session = ready_session(Canvas::spec(), &pinned);
        let client = DrawingClient::new(session.client());
        let mut pending = client.draw(9).enqueue().unwrap();
        let mut wake = register(&pinned, Pin::new(&mut pending));
        let mut other = (outcome == Err(Error::Malformed)).then(|| client.draw(9).enqueue().unwrap());
        let abandoned = other.as_mut().map(|p| register(&pinned, Pin::new(p)));
        let mut pipe = peer.recv().await.unwrap();
        let (ticket, _): (u64, Start) = pipe.read(4096).await.unwrap();
        match outcome {
            Ok(()) => pipe.write((ticket, Frame::Reply(encode(()).unwrap())), 4096).await.unwrap(),
            Err(Error::Timeout) => advance(LIMIT).await,
            Err(Error::Disconnected) => drop(pipe),
            Err(error) => pipe.write((ticket, Frame::Failed(error)), 4096).await.unwrap(),
        }
        assert_eq!(timeout(LIMIT, wake.recv()).await.unwrap(), Some(true), "{outcome:?}");
        assert_eq!(pending.await, outcome);
        if let Some(mut rx) = abandoned {
            assert_eq!(rx.try_recv(), Ok(true));
            assert_eq!(other.unwrap().await, Err(Error::Disconnected));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn expiry_before_the_driver_runs_wakes_the_consumer_after_unlocking() {
    let (transport, peer) = channel();
    let pinned = Channel::new(transport, Limits::default());
    let session = ready_session(Canvas::spec(), &pinned);
    let client = DrawingClient::new(session.client());
    let mut pending = client.draw(9).enqueue().unwrap();
    let mut wake = register(&pinned, Pin::new(&mut pending));
    advance(LIMIT).await;
    assert_eq!(timeout(LIMIT, wake.recv()).await.unwrap(), Some(true));
    assert_eq!(pending.await, Err(Error::Timeout));
    assert!(peer.is_empty());
}

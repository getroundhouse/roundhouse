use std::future::IntoFuture;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rrpc::{Admission, Apply, Error, Result, encode};
use rrpc_views::{View, ViewExt};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::frame::{Frame, Start};
use crate::tests::{authenticate, channel, ready_session};
use crate::{Channel, Limits, Pipe, Session};

const WAIT: Duration = Duration::from_secs(2);
const LIMIT: usize = 4096;

#[rrpc::message]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Gauge {
    #[n(1)]
    reading: u64,
    #[n(2)]
    through: u64,
}

impl Apply<u64> for Gauge {
    fn validate(&self, through: u64) -> Result<()> {
        if self.through != through {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, reading: u64, through: u64) -> Result<()> {
        self.reading = reading;
        self.through = through;
        if reading == 0 {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    fn progress(&mut self, through: u64) -> Result<()> {
        self.through = through;
        Ok(())
    }
}

#[rrpc::service]
trait Meter {
    #[subscription]
    fn gauge() -> State<Gauge, u64>;

    #[subscription]
    fn picture() -> Admission<Live<Gauge, u64>, u8>;
}

#[rrpc::protocol(subscription_open_timeout = WAIT, subscription_read_timeout = WAIT)]
trait Display: Meter {}

fn meter() -> (Session, MeterClient, mpsc::Receiver<Pipe>) {
    let mut session = Session::new(Display::spec());
    let client = MeterClient::new(session.client());
    let peer = dial(&mut session);
    (session, client, peer)
}

fn dial(session: &mut Session) -> mpsc::Receiver<Pipe> {
    let (transport, peer) = channel();
    authenticate(session, transport, Limits { watches: 1, ..Limits::default() });
    peer
}

async fn request(peer: &mut mpsc::Receiver<Pipe>, minimum: Option<u64>) -> Pipe {
    let mut pipe = waiting::task::for_signal("watch request", peer.recv()).await.unwrap();
    let start: Start = pipe.read(LIMIT).await.unwrap();
    assert!(start.watching);
    assert_eq!(start.minimum, minimum);
    pipe
}

async fn baseline(pipe: &mut Pipe, through: u64, reading: u64) {
    let bytes = encode(Gauge { reading, through }).unwrap();
    pipe.write(Frame::Accepted { through, size: bytes.len() as u64 }, LIMIT).await.unwrap();
    pipe.write(Frame::Page(bytes), LIMIT).await.unwrap();
}

async fn opened(
    client: &MeterClient,
    peer: &mut mpsc::Receiver<Pipe>,
) -> (View<Gauge>, Pipe, tokio::task::JoinHandle<()>) {
    let (opened, pipe) = tokio::join!(client.gauge().at_least(4).view().into_future(), async {
        let mut pipe = request(peer, Some(4)).await;
        baseline(&mut pipe, 5, 10).await;
        pipe
    });
    let (view, driver) = opened.unwrap();
    view.changed().try_recv().unwrap();
    (view, pipe, tokio::spawn(driver))
}

async fn changed(view: &View<Gauge>) {
    waiting::task::for_signal("view change", view.changed().recv_async()).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn replacement_is_stale_even_before_a_frame_and_requires_a_whole_picture_at_the_same_revision() {
    let (mut session, client, mut peer) = meter();
    let (view, _old, _driver) = opened(&client, &mut peer).await;
    let first = view.wait_through(5, Instant::now()).unwrap();
    session.disconnected();
    let mut replacement = dial(&mut session);

    assert_eq!(view.wait_through(5, Instant::now()), Err(Error::Timeout));
    changed(&view).await;
    let stale = view.current().unwrap().unwrap();
    assert!(!stale.fresh);
    assert!(Arc::ptr_eq(&first, &stale.value));

    let mut pipe = request(&mut replacement, Some(4)).await;
    let bytes = encode(Gauge { reading: 20, through: 5 }).unwrap();
    pipe.write(Frame::Accepted { through: 5, size: bytes.len() as u64 }, LIMIT).await.unwrap();
    pipe.write(Frame::Page(bytes[..1].to_vec()), LIMIT).await.unwrap();
    assert_eq!(view.current().unwrap().unwrap(), stale);
    pipe.write(Frame::Page(bytes[1..].to_vec()), LIMIT).await.unwrap();
    changed(&view).await;
    assert_eq!(view.wait_through(5, Instant::now()).unwrap().reading, 20);
}

#[tokio::test(start_paused = true)]
async fn a_queued_change_from_before_lag_cannot_publish_or_break_the_replacement() {
    let (_session, client, mut peer) = meter();
    let (opened, mut pipe) = tokio::join!(client.gauge().view().into_future(), async {
        let mut pipe = request(&mut peer, None).await;
        baseline(&mut pipe, 5, 10).await;
        pipe
    });
    let (view, driver) = opened.unwrap();
    view.changed().try_recv().unwrap();

    // Delay the consumer until the runtime has queued an invalid change and begun recovery.
    pipe.write(Frame::Value(encode(0u64).unwrap(), 6), LIMIT).await.unwrap();
    pipe.write(Frame::Failed(Error::Lagged), LIMIT).await.unwrap();
    let mut retry = request(&mut peer, Some(6)).await;
    assert!(!view.current().unwrap().unwrap().fresh);
    let running = tokio::spawn(driver);
    changed(&view).await;
    assert_eq!(view.current().unwrap().unwrap().through, 5);
    baseline(&mut retry, 6, 30).await;
    changed(&view).await;
    assert_eq!(view.wait_through(6, Instant::now()).unwrap().reading, 30);

    retry.write(Frame::Failed(Error::Unauthorized), LIMIT).await.unwrap();
    timeout(WAIT, running).await.unwrap().unwrap();
    assert_eq!(view.current(), Err(Error::Unauthorized));
}

#[tokio::test(start_paused = true)]
async fn failed_application_keeps_the_previous_progress_until_an_explicit_reopen() {
    let (_session, client, mut peer) = meter();
    let (view, mut pipe, running) = opened(&client, &mut peer).await;
    pipe.write(Frame::Progress(8), LIMIT).await.unwrap();
    changed(&view).await;
    let before = view.wait_through(8, Instant::now()).unwrap();
    assert_eq!(*before, Gauge { reading: 10, through: 8 });

    pipe.write(Frame::Value(encode(0u64).unwrap(), 9), LIMIT).await.unwrap();
    timeout(WAIT, running).await.unwrap().unwrap();
    let stale = view.current().unwrap().unwrap();
    assert!(Arc::ptr_eq(&before, &stale.value));
    assert_eq!(stale.through, 8);
    assert!(!stale.fresh);
    assert_eq!(view.wait_through(9, Instant::now()), Err(Error::Malformed));

    let (_session, restored, mut peer) = meter();
    let driver = tokio::spawn(view.connect(restored.gauge().view()));
    view.changed().try_recv().unwrap();
    let mut pipe = request(&mut peer, None).await;
    baseline(&mut pipe, 2, 11).await;
    changed(&view).await;
    assert_eq!(*view.wait_through(2, Instant::now()).unwrap(), Gauge { reading: 11, through: 2 });
    assert_eq!(view.wait_through(8, Instant::now()), Err(Error::Timeout));
    drop(view);
    timeout(WAIT, driver).await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn only_the_last_observer_releases_the_idle_watch_and_its_slot() {
    let (transport, mut peer) = channel();
    let pinned = Channel::new(transport, Limits { watches: 1, ..Limits::default() });
    let session = ready_session(Display::spec(), &pinned);
    let client = MeterClient::new(session.client());
    let (view, mut pipe, running) = opened(&client, &mut peer).await;
    let other = view.clone();
    drop(view);
    pipe.write(Frame::Progress(6), LIMIT).await.unwrap();
    changed(&other).await;
    assert_eq!(pinned.watches.available_permits(), 0);
    drop(other);

    timeout(WAIT, running).await.unwrap().unwrap();
    assert!(timeout(WAIT, pipe.recv.read_u8()).await.unwrap().is_err());
    assert_eq!(pinned.watches.available_permits(), 1);
}

#[tokio::test(start_paused = true)]
async fn live_views_keep_typed_refusal_and_clear_the_picture_on_recovery_refusal() {
    let (mut session, client, mut peer) = meter();
    let (refused, ()) = tokio::join!(client.picture().view(), async {
        request(&mut peer, None).await.write(Frame::Refused(encode(7u8).unwrap()), LIMIT).await.unwrap();
    });
    assert!(matches!(refused, Ok(Admission::Refused(7))));
    let (opened, _old) = tokio::join!(client.picture().view(), async {
        let mut pipe = request(&mut peer, None).await;
        baseline(&mut pipe, 3, 10).await;
        pipe
    });
    let Admission::Accepted((view, driver)) = opened.unwrap() else { panic!() };
    assert_eq!(view.wait_through(3, Instant::now()).unwrap().reading, 10);
    let running = tokio::spawn(driver);

    session.disconnected();
    let mut peer = dial(&mut session);
    request(&mut peer, None).await.write(Frame::Refused(encode(8u8).unwrap()), LIMIT).await.unwrap();
    timeout(WAIT, running).await.unwrap().unwrap();
    assert_eq!(view.current(), Err(Error::Unavailable));
}

#[tokio::test(start_paused = true)]
async fn neither_a_low_open_nor_an_inconsistent_replacement_can_publish() {
    let (mut session, client, mut peer) = meter();
    let (low, ()) = tokio::join!(client.gauge().at_least(6).view().into_future(), async {
        baseline(&mut request(&mut peer, Some(6)).await, 5, 10).await;
    });
    assert!(matches!(low, Err(Error::Lagged)));
    let (view, _old, running) = opened(&client, &mut peer).await;
    session.disconnected();
    let mut peer = dial(&mut session);

    let mut replacement = request(&mut peer, Some(4)).await;
    let bytes = encode(Gauge { reading: 20, through: 4 }).unwrap();
    replacement.write(Frame::Accepted { through: 5, size: bytes.len() as u64 }, LIMIT).await.unwrap();
    replacement.write(Frame::Page(bytes), LIMIT).await.unwrap();
    timeout(WAIT, running).await.unwrap().unwrap();

    let last = view.current().unwrap().unwrap();
    assert!(!last.fresh);
    assert_eq!(last.value.reading, 10);
    assert_eq!(view.wait_through(5, Instant::now()), Err(Error::Malformed));
}

#[tokio::test(start_paused = true)]
async fn dropping_the_driver_leaves_a_stale_value_and_a_replacement_cannot_revive_it() {
    let (mut session, client, mut peer) = meter();
    let (view, _old, running) = opened(&client, &mut peer).await;
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
    changed(&view).await;
    session.disconnected();
    let _peer = dial(&mut session);
    assert!(!view.current().unwrap().unwrap().fresh);
    assert_eq!(view.wait_through(5, Instant::now()), Err(Error::Disconnected));
}

#[tokio::test(start_paused = true)]
async fn a_redial_keeps_the_stale_picture_until_a_whole_lower_revision_arrives_and_revocation_clears_it() {
    let (mut session, client, mut peer) = meter();
    let (view, _old, running) = opened(&client, &mut peer).await;
    let previous = view.wait_through(5, Instant::now()).unwrap();
    session.disconnected();
    changed(&view).await;
    let stale = view.current().unwrap().unwrap();
    assert!(!stale.fresh);
    assert!(Arc::ptr_eq(&previous, &stale.value));

    let mut peer = dial(&mut session);
    let mut pipe = request(&mut peer, Some(4)).await;
    let bytes = encode(Gauge { reading: 20, through: 4 }).unwrap();
    pipe.write(Frame::Accepted { through: 4, size: bytes.len() as u64 }, LIMIT).await.unwrap();
    pipe.write(Frame::Page(bytes[..1].to_vec()), LIMIT).await.unwrap();
    assert_eq!(view.current().unwrap().unwrap(), stale);
    pipe.write(Frame::Page(bytes[1..].to_vec()), LIMIT).await.unwrap();
    changed(&view).await;
    assert_eq!(view.wait_through(4, Instant::now()).unwrap().reading, 20);
    assert_eq!(view.wait_through(5, Instant::now()), Err(Error::Timeout));

    session.end(Error::Unauthorized);
    waiting::task::for_signal("watch driver stopped", running).await.unwrap();
    assert_eq!(view.current(), Err(Error::Unauthorized));
}

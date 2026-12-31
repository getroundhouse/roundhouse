use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rrpc::{Change, Context, Domain, Error, Feed, FeedSource, HandlerResult, Rest, Router, Update};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::tests::{channel, ready_session};
use crate::{Channel, Limits, Server, ServerDrain, Session};

const LIMIT: Duration = Duration::from_secs(5);
const SHORT: Duration = Duration::from_millis(200);

struct Till;
impl Domain for Till {
    type Key = u64;

    const NAME: &'static str = "till";
}

#[rrpc::service]
trait Opening {
    #[subscription]
    fn progress() -> State<u64, u64>;
}

#[rrpc::service]
trait Sales {
    #[rpc(timeout = LIMIT)]
    fn sell(id: u64) -> Command<u64>;

    #[rpc(timeout = LIMIT, ordering = Till(till))]
    fn ring(till: u64, id: u64) -> Command<u64>;
}

#[rrpc::protocol(subscription_open_timeout = LIMIT, subscription_read_timeout = LIMIT)]
trait ToShop: Opening + Sales {}

#[derive(Clone)]
struct Doors(watch::Receiver<u64>);

impl FeedSource<u64> for Doors {
    async fn next(&mut self) -> rrpc::Result<Change<u64>> {
        self.0.changed().await.map_err(|_| Error::Disconnected)?;
        let value = *self.0.borrow_and_update();
        Ok(Change::Value { value, through: value })
    }
}

impl Opening for Doors {
    fn progress(&self, _: Context) -> impl Future<Output = rrpc::Result<Feed<u64, u64>>> {
        let mut following = self.clone();
        let first = *following.0.borrow_and_update();
        std::future::ready(Ok(Feed::new(first, first).follow(following)))
    }
}

#[derive(Default)]
struct Sold(AtomicU64);

impl Sales for Arc<Sold> {
    fn sell(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        std::future::ready(cx.reply(id))
    }

    fn ring(&self, cx: Context, _: u64, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        self.sell(cx, id)
    }
}

struct Shop {
    _session: Session,
    opening: OpeningClient,
    sales: SalesClient,
    progress: watch::Sender<u64>,
    sold: Arc<Sold>,
    drain: ServerDrain,
}

fn opening_up() -> (Shop, Rest) {
    let (transport, arrivals) = channel();
    let session = ready_session(ToShop::spec(), &Channel::new(transport, Limits::default()));
    let (progress, seen) = watch::channel(0);
    let mut router = Router::new(ToShop::spec());
    OpeningService::register(&mut router, Arc::new(Doors(seen)));
    let (router, rest) = router.rest_later();
    let drain = ServerDrain::default();
    let server = Server::new(router, Limits::default()).with_server_drain(drain.clone());
    tokio::spawn(server.serve_pipes(arrivals));
    let (opening, sales) = (OpeningClient::new(session.client()), SalesClient::new(session.client()));
    (Shop { _session: session, opening, sales, progress, sold: Arc::default(), drain }, rest)
}

fn selling(shop: &Shop) -> Router {
    let mut router = Router::new(ToShop::spec());
    SalesService::register(&mut router, Arc::new(shop.sold.clone()));
    router
}

#[tokio::test(start_paused = true)]
async fn a_service_answers_before_the_rest_and_its_watch_carries_on_after() {
    let (shop, rest) = opening_up();
    let mut watch = shop.opening.progress().watch().await.unwrap();
    assert_eq!(watch.initial, 0);
    shop.progress.send_replace(43);
    assert!(matches!(watch.next().await, Ok(Update::Value(43))));
    assert_eq!(shop.sales.sell(1).await, Err(Error::Unavailable));

    rest.serve(selling(&shop));
    shop.progress.send_replace(100);
    assert!(matches!(watch.next().await, Ok(Update::Value(100))));
    assert_eq!(shop.sales.sell(2).await, Ok(2));
    assert_eq!(shop.sold.0.load(Ordering::Relaxed), 1);
}

#[tokio::test(start_paused = true)]
async fn ordered_calls_refused_before_the_rest_never_run_and_later_ones_do() {
    let (shop, rest) = opening_up();
    let early = [shop.sales.ring(7, 1).enqueue().unwrap(), shop.sales.ring(7, 2).enqueue().unwrap()];
    for call in early {
        assert_eq!(timeout(SHORT, call).await.unwrap(), Err(Error::Unavailable));
    }
    rest.serve(selling(&shop));
    let late = [shop.sales.ring(7, 3).enqueue().unwrap(), shop.sales.ring(7, 4).enqueue().unwrap()];
    for (call, id) in late.into_iter().zip([3, 4]) {
        assert_eq!(call.await, Ok(id));
    }
    assert_eq!(shop.sold.0.load(Ordering::Relaxed), 2);
}

#[tokio::test(start_paused = true)]
async fn shutting_down_before_the_rest_waits_for_nothing() {
    let (shop, _rest) = opening_up();
    drop(shop.sales.sell(1).enqueue().unwrap());
    assert_eq!(shop.sales.sell(2).await, Err(Error::Unavailable));
    timeout(SHORT, shop.drain.begin_shutdown()).await.unwrap();
}

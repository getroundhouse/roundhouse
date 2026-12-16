use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rrpc::{Admission, Context, Error, Feed, Reply, Result, Update, Watch};
use rrpc_runtime::{Limits, Optional, Server, Session, register};
use tokio::sync::Notify;

use super::print::Loopback;

#[rrpc::service]
trait Stock {
    #[subscription]
    fn trays() -> Admission<State<u64, u64>, u8>;

    #[subscription]
    fn supplies() -> Admission<State<u64, u64>, u8>;

    #[rpc(timeout=Duration::from_secs(2),retry=never)]
    fn print() -> Command<()>;
}

#[rrpc::protocol(subscription_open_timeout=Duration::from_secs(3),subscription_read_timeout=Duration::from_secs(5))]
trait Monitor: Stock {}

#[derive(Clone, Default)]
struct Warehouse {
    printed: Arc<AtomicUsize>,
    required: Option<u64>,
    delay: Option<Arc<Notify>>,
}

impl Warehouse {
    fn connection(self) -> Loopback {
        Loopback(Server::new(Monitor::server(self), Limits::default()))
    }
}

type Opening = Result<Admission<Feed<u64, u64>, u8>>;

impl Stock for Warehouse {
    fn trays(&self, _: Context) -> impl Future<Output = Opening> + Send {
        std::future::ready(Ok(self.required.map_or(Admission::Refused(1), |n| Admission::Accepted(Feed::new(n, n)))))
    }

    async fn supplies(&self, _: Context) -> Opening {
        if let Some(delay) = &self.delay {
            delay.notified().await;
        }
        Ok(Admission::Refused(2))
    }

    fn print(&self, _: Context) -> impl Future<Output = Result<Reply<()>>> + Send {
        self.printed.fetch_add(1, Ordering::Relaxed);
        std::future::ready(Ok(Reply::new(())))
    }
}

// The host runs replacement and dependent calls on one owner task. A concurrent
// host must serialize them because ready() cannot reserve a connection.
struct Ready {
    client: StockClient,
    trays: Watch<u64, u64>,
    applied: u64,
    optional: Option<Optional<Admission<Watch<u64, u64>, u8>>>,
}

impl Ready {
    async fn open(session: Session) -> Result<Admission<Self, u8>> {
        let client = StockClient::new(Monitor::client(session));
        let batch = register(client.trays().watch(), client.supplies().watch()).await?;
        Ok(match batch {
            Admission::Accepted((trays, optional)) => {
                Admission::Accepted(Self { client, applied: trays.initial, trays, optional: Some(optional) })
            }
            Admission::Refused(r) => Admission::Refused(r),
        })
    }

    async fn print(&mut self) -> Result<()> {
        if !self.trays.ready() || self.applied != self.trays.through() {
            return Err(Error::Unavailable);
        }
        self.client.print().await.map(|reply| reply.value)
    }
}

#[tokio::test(start_paused = true)]
async fn dependent_calls_require_the_current_baseline_while_optional_data_can_be_slow_or_refused() {
    let mut warehouse = Warehouse::default();
    let session = Session::new(warehouse.clone().connection(), Limits::default());
    assert!(matches!(Ready::open(session.clone()).await.unwrap(), Admission::Refused(1)));
    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 0);

    let delay = Arc::new(Notify::new());
    warehouse.required = Some(3);
    warehouse.delay = Some(delay.clone());
    session.replace(warehouse.clone().connection()).unwrap();
    let before = tokio::time::Instant::now();
    let Admission::Accepted(mut ready) = Ready::open(session.clone()).await.unwrap() else { panic!() };
    ready.print().await.unwrap();
    assert_eq!(before.elapsed(), Duration::ZERO);
    delay.notify_one();
    assert!(matches!(ready.optional.take().unwrap().finish().await.unwrap(), Admission::Refused(2)));

    warehouse.required = Some(4);
    session.replace(warehouse.clone().connection()).unwrap();
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    let Update::Replace(baseline) = ready.trays.next().await.unwrap() else { panic!() };
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    ready.applied = baseline;
    ready.print().await.unwrap();

    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 2);
}

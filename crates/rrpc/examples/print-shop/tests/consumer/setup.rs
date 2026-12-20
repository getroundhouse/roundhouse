use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rrpc::{Admission, AtRevision, Context, Error, Feed, HandlerResult, Result, Update, Watch};
use rrpc_runtime::{Limits, Optional, Server, Session, register};
use tokio::sync::Notify;

use super::transport::Loopback;

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    #[n(1)]
    NoTray,
    #[n(2)]
    SuppliesHidden,
}

#[rrpc::service]
trait Stock {
    #[subscription]
    fn trays() -> Admission<State<u64, u64>, Refusal>;

    #[subscription]
    fn supplies() -> Admission<State<u64, u64>, Refusal>;

    #[rpc(timeout=Duration::from_secs(2))]
    fn print() -> Command<()>;
}

#[rrpc::protocol(subscription_open_timeout=Duration::from_secs(3),subscription_read_timeout=Duration::from_secs(5))]
trait Monitor: Stock {}

#[derive(Clone, Default)]
struct Warehouse {
    printed: Arc<AtomicUsize>,
    required: Option<AtRevision<u64>>,
    delay: Option<Arc<Notify>>,
}

impl Warehouse {
    fn connection(self) -> Loopback {
        Loopback(Server::new(Monitor::server(self), Limits::default()))
    }
}

type Opening = Result<Admission<Feed<u64, u64>, Refusal>>;

impl Stock for Warehouse {
    fn trays(&self, _: Context) -> impl Future<Output = Opening> + Send {
        std::future::ready(Ok(self.required.map_or(Admission::Refused(Refusal::NoTray), |trays| {
            Admission::Accepted(Feed::new(trays.value, trays.revision))
        })))
    }

    async fn supplies(&self, _: Context) -> Opening {
        if let Some(delay) = &self.delay {
            delay.notified().await;
        }
        Ok(Admission::Refused(Refusal::SuppliesHidden))
    }

    fn print(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> + Send {
        self.printed.fetch_add(1, Ordering::Relaxed);
        std::future::ready(cx.reply(()))
    }
}

// The host runs replacement and dependent calls on one owner task. A concurrent
// host must serialize them because ready() cannot reserve a connection.
struct Ready {
    client: StockClient,
    trays: Watch<u64, u64>,
    applied: AtRevision<u64>,
    optional: Option<Optional<Admission<Watch<u64, u64>, Refusal>>>,
}

impl Ready {
    async fn open(session: Session) -> Result<Admission<Self, Refusal>> {
        let client = StockClient::new(Monitor::client(session));
        let batch = register(client.trays().watch(), client.supplies().watch()).await?;
        Ok(match batch {
            Admission::Accepted((trays, optional)) => {
                let applied = AtRevision { value: trays.initial, revision: trays.through() };
                Admission::Accepted(Self { client, applied, trays, optional: Some(optional) })
            }
            Admission::Refused(r) => Admission::Refused(r),
        })
    }

    async fn print(&mut self) -> Result<()> {
        if !self.trays.ready() || self.applied.revision != self.trays.through() {
            return Err(Error::Unavailable);
        }
        self.client.print().await
    }
}

#[tokio::test(start_paused = true)]
async fn dependent_calls_require_the_current_baseline_while_optional_data_can_be_slow_or_refused() {
    let mut warehouse = Warehouse::default();
    let session = Session::new(warehouse.clone().connection(), Limits::default());
    assert!(matches!(Ready::open(session.clone()).await.unwrap(), Admission::Refused(Refusal::NoTray)));
    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 0);

    let delay = Arc::new(Notify::new());
    warehouse.required = Some(AtRevision { value: 3, revision: 41 });
    warehouse.delay = Some(delay.clone());
    session.replace(warehouse.clone().connection()).unwrap();
    let before = tokio::time::Instant::now();
    let Admission::Accepted(mut ready) = Ready::open(session.clone()).await.unwrap() else { panic!() };
    ready.print().await.unwrap();
    assert_eq!(before.elapsed(), Duration::ZERO);
    delay.notify_one();
    assert!(matches!(
        ready.optional.take().unwrap().finish().await.unwrap(),
        Admission::Refused(Refusal::SuppliesHidden)
    ));

    warehouse.required = Some(AtRevision { value: 4, revision: 42 });
    session.replace(warehouse.clone().connection()).unwrap();
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    let Update::Replace(baseline) = ready.trays.next().await.unwrap() else { panic!() };
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    ready.applied = AtRevision { value: baseline, revision: ready.trays.through() };
    ready.print().await.unwrap();

    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 2);
}

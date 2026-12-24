use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rrpc::{Admission, AtRevision, Context, Error, Feed, HandlerResult, Result, Update, Watch};
use rrpc_runtime::{Limits, Optional, Session, register};
use tokio::sync::Notify;
use waiting::task::for_signal;

use super::transport::loopback;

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
    fn connect(&self, session: &mut Session) {
        let channel = loopback(Monitor::server(self.clone()), Limits::default());
        session.authenticated(&channel).unwrap();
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

// The host applies baselines and admits dependent calls on one task. A watch's ready() check
// cannot reserve a connection for a later call.
struct Ready {
    client: StockClient,
    trays: Watch<u64, u64>,
    applied: AtRevision<u64>,
    optional: Option<Optional<Admission<Watch<u64, u64>, Refusal>>>,
}

impl Ready {
    async fn open(session: &Session) -> Result<Admission<Self, Refusal>> {
        let client = StockClient::new(session.client());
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
    let mut session = Session::new(Monitor::spec());
    warehouse.connect(&mut session);
    assert!(matches!(Ready::open(&session).await.unwrap(), Admission::Refused(Refusal::NoTray)));
    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 0);

    let delay = Arc::new(Notify::new());
    warehouse.required = Some(AtRevision { value: 3, revision: 41 });
    warehouse.delay = Some(delay.clone());
    session.disconnected();
    warehouse.connect(&mut session);
    let before = tokio::time::Instant::now();
    let Admission::Accepted(mut ready) = Ready::open(&session).await.unwrap() else { panic!() };
    ready.print().await.unwrap();
    assert_eq!(before.elapsed(), Duration::ZERO);
    delay.notify_one();
    assert!(matches!(
        ready.optional.take().unwrap().finish().await.unwrap(),
        Admission::Refused(Refusal::SuppliesHidden)
    ));

    let Admission::Accepted(mut with_minimum) = ready.client.trays().at_least(41).watch().await.unwrap() else {
        panic!()
    };
    warehouse.required = Some(AtRevision { value: 4, revision: 1 });
    session.disconnected();
    warehouse.connect(&mut session);
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    let Update::Replace(baseline) = for_signal("the new tray list", ready.trays.next()).await.unwrap() else {
        panic!()
    };
    assert_eq!(ready.print().await, Err(Error::Unavailable));
    ready.applied = AtRevision { value: baseline, revision: ready.trays.through() };
    assert_eq!(ready.applied, warehouse.required.unwrap());
    let below_minimum = for_signal("the explicit minimum to reject the new list", with_minimum.next()).await;
    assert!(matches!(below_minimum, Err(Error::Lagged)));
    ready.print().await.unwrap();

    assert_eq!(warehouse.printed.load(Ordering::Relaxed), 2);
}

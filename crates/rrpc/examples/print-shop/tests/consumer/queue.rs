use std::sync::Arc;
use std::time::Duration;

use print_shop::{PrintShop, connection};
use rrpc::{Context, Domain, HandlerResult, Reply};
use rrpc_runtime::{Connection, Limits};
use rrpc_stdio::{Side, negotiate_profile};
use tokio::io::{duplex, split};
use tokio::sync::{Notify, mpsc};

use super::{endpoint, peers};

struct Printer;
impl Domain for Printer {
    type Key = u64;

    const NAME: &'static str = "printer";
}

#[rrpc::service]
trait Pages {
    #[rpc(timeout = Duration::from_secs(3), retry = never, ordering = Printer(printer))]
    fn print(printer: u64, page: u64) -> Command<u64>;
}

#[rrpc::protocol(profile = PrintShop, caller = Side::Initiator)]
trait ToDesk: Pages {}

#[rrpc::protocol(profile = PrintShop, caller = Side::Initiator)]
trait ToPress: Pages {}

struct Desk(PagesClient);

impl Pages for Desk {
    fn print(&self, cx: Context, printer: u64, page: u64) -> impl Future<Output = HandlerResult<u64>> {
        std::future::ready(cx.forward(self.0.print(printer, page)))
    }
}

struct Press(mpsc::Sender<u64>, Arc<Notify>);

impl Pages for Press {
    async fn print(&self, cx: Context, _: u64, page: u64) -> HandlerResult<u64> {
        self.0.try_send(page).unwrap();
        if page == 1 {
            self.1.notified().await;
        }
        cx.committed(page, page)
    }
}

#[tokio::test]
async fn one_printer_can_pause_while_another_finishes_across_iroh_and_stdio() {
    let limits = Limits { calls: 4, ..Limits::default() };
    let (sent, mut received) = mpsc::channel(4);
    let resume = Arc::new(Notify::new());
    let press = ToPress::server(Press(sent, resume.clone()));
    let (a, b) = duplex(512);
    let (ar, aw) = split(a);
    let (br, bw) = split(b);
    let (link, peer) = tokio::try_join!(
        negotiate_profile::<PrintShop>(ar, aw, Side::Initiator, vec![1], limits),
        negotiate_profile::<PrintShop>(br, bw, Side::Responder, vec![2], limits)
    )
    .unwrap();
    let _printing = Connection::<PrintShop>::builder(peer).with_limits(limits).serve(press).start().unwrap();
    let link = Connection::<PrintShop>::builder(link).with_limits(limits).start().unwrap();
    let desk = Desk(PagesClient::new(link.client::<ToPress>().unwrap()));
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let _serving = connection(b).with_limits(limits).serve(ToDesk::server(desk)).start().unwrap();
    let counter = connection(a).with_limits(limits).start().unwrap();
    let client = PagesClient::new(counter.client::<ToDesk>().unwrap());

    let first = client.print(1, 1).enqueue().unwrap();
    drop(client.print(1, 2).enqueue().unwrap());
    let last = client.print(1, 3).with_reply().enqueue().unwrap();
    assert_eq!(tokio::time::timeout(Duration::from_secs(3), received.recv()).await.unwrap(), Some(1));
    assert_eq!(client.print(2, 4).await, Ok(4));
    assert_eq!(received.try_recv().unwrap(), 4);
    resume.notify_one();
    assert_eq!(last.await, Ok(Reply::committed(3, 3)));
    assert_eq!(first.await, Ok(1));
    assert_eq!(received.try_recv().unwrap(), 2);
    assert_eq!(received.try_recv().unwrap(), 3);
    assert_eq!(client.print(1, 5).await, Ok(5));
    assert_eq!(received.try_recv().unwrap(), 5);
}

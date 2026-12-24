use std::sync::Arc;
use std::time::Duration;

use print_shop::{CatalogClient, PrintShop, Storefront, connection};
use rrpc::{Context, Domain, Error, HandlerResult};
use rrpc_runtime::{Connection, Duplex, Limits};
use rrpc_stdio::{Side, negotiate_profile};
use tokio::io::{duplex, split};
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;

use super::duplex::pipes;
use super::shop::title;
use super::transport::connected;
use super::{endpoint, peers};

struct Printer;
impl Domain for Printer {
    type Key = u64;

    const NAME: &'static str = "printer";
}

#[rrpc::service]
trait Pages {
    #[rpc(timeout = Duration::from_secs(3), ordering = Printer(printer))]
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
        cx.reply(page)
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
    let press = connected(ToPress::spec(), link.channel()).unwrap();
    let desk = Desk(PagesClient::new(press.client()));
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let _serving = connection(b).with_limits(limits).serve(ToDesk::server(desk)).start().unwrap();
    let counter = connection(a).with_limits(limits).start().unwrap();
    let desk = connected(ToDesk::spec(), counter.channel()).unwrap();
    let client = PagesClient::new(desk.client());

    let first = client.print(1, 1).enqueue().unwrap();
    drop(client.print(1, 2).enqueue().unwrap());
    let last = client.print(1, 3).enqueue().unwrap();
    assert_eq!(waiting::task::for_signal("first page to reach press", received.recv()).await, Some(1));
    assert_eq!(client.print(2, 4).await, Ok(4));
    assert_eq!(received.try_recv().unwrap(), 4);
    resume.notify_one();
    assert_eq!(last.await, Ok(3));
    assert_eq!(first.await, Ok(1));
    assert_eq!(received.try_recv().unwrap(), 2);
    assert_eq!(received.try_recv().unwrap(), 3);
    assert_eq!(client.print(1, 5).await, Ok(5));
    assert_eq!(received.try_recv().unwrap(), 5);
}

#[tokio::test(start_paused = true)]
async fn closing_or_replacing_a_connection_ends_the_drain_on_the_old_transport() {
    // The old link must wake both calls well before their RPC deadlines.
    const WITHIN: Duration = Duration::from_millis(200);
    for replace in [false, true] {
        let (a, peer) = pipes::<PrintShop>().await;
        let mut link = Connection::<PrintShop>::builder(a).start().unwrap();
        let mut store = connected(Storefront::spec(), link.channel()).unwrap();
        let mut press = connected(ToPress::spec(), link.channel()).unwrap();
        let catalog = CatalogClient::new(store.client());
        let pages = PagesClient::new(press.client());
        drop(catalog.rename(title("held")).enqueue().unwrap());
        drop(pages.print(1, 1).enqueue().unwrap());

        // Keep both remote pipes open. Only the local connection can release the waits.
        let _first = timeout(WITHIN, peer.accept()).await.unwrap().unwrap();
        let _second = timeout(WITHIN, peer.accept()).await.unwrap().unwrap();
        let mut drain = std::pin::pin!(link.drain_commands());
        assert!(timeout(WITHIN, &mut drain).await.is_err());
        let (next, _next_peer) = pipes::<PrintShop>().await;
        if replace {
            store.disconnected();
            press.disconnected();
            link = Connection::<PrintShop>::builder(next).start().unwrap();
            for session in [&mut store, &mut press] {
                session.authenticated(link.channel()).unwrap();
            }
        } else {
            link.close(Error::Disconnected);
        }
        timeout(WITHIN, drain).await.unwrap();
        assert!(matches!(timeout(WITHIN, peer.accept()).await, Ok(Err(Error::Disconnected))));
    }
}

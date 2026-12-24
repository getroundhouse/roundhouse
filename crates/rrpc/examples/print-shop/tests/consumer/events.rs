use std::sync::Arc;
use std::time::Duration;

use print_shop::{PrintShop, connection};
use rrpc::{Context, EventFeed, HandlerResult, Result};
use rrpc_runtime::{Limits, Publishers, Session};

use super::{endpoint, peers};

const CHATS: usize = 128;
const WAIT: Duration = Duration::from_secs(3);

#[rrpc::message(transparent)]
#[derive(Clone, Copy)]
struct Position(u64);

impl From<u64> for Position {
    fn from(n: u64) -> Self {
        Self(n)
    }
}

impl From<Position> for u64 {
    fn from(position: Position) -> Self {
        position.0
    }
}

#[rrpc::service]
trait Runs {
    #[subscription(processing = exactly_once)]
    fn events(chat: u64) -> Events<u64, Position>;

    #[rpc(timeout = WAIT)]
    fn attachment(id: u64) -> Query<u64>;
}

#[rrpc::protocol(profile = PrintShop, subscription_open_timeout = WAIT, subscription_read_timeout = WAIT)]
trait Worker: Runs {}

#[derive(Clone)]
struct Printer(Publishers);

impl Runs for Printer {
    fn events(&self, cx: Context, chat: u64) -> impl Future<Output = Result<EventFeed<u64, Position>>> {
        std::future::ready(self.0.open(RunsService::events(chat), &cx))
    }

    fn attachment(&self, cx: Context, id: u64) -> impl Future<Output = HandlerResult<u64>> {
        std::future::ready(cx.reply(id))
    }
}

#[tokio::test]
async fn a_replacement_has_credit_for_every_chat_and_their_attachment_reads() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let rpc = Publishers::new(4096, Limits::default());
    let serve = |peer| connection(peer).serve(Worker::server(Printer(rpc.clone()))).start().unwrap();
    let (a, b) = peers(&caller, &owner).await;
    let server = serve(b);
    let mut session = Session::new(Worker::spec());
    let client = RunsClient::new(session.client());
    let link = connection(a).start().unwrap();
    session.authenticated(link.channel()).unwrap();
    let together = Arc::new(tokio::sync::Barrier::new(CHATS));
    let mut openings = tokio::task::JoinSet::new();
    for chat in 1..=CHATS as u64 {
        rpc.publish(RunsService::events(chat), chat).unwrap();
        let api = client.clone();
        let together = together.clone();
        openings.spawn(async move {
            api.events(chat)
                .process_with(move |event| {
                    let api = api.clone();
                    let together = together.clone();
                    async move {
                        assert_eq!(event.cursor().through, event.position.0);
                        together.wait().await;
                        assert_eq!(api.attachment(event.value).await?, chat);
                        Ok(())
                    }
                })
                .watch()
                .await
                .unwrap()
        });
    }
    let watches = waiting::task::for_signal("all chat watches to open", openings.join_all()).await;
    waiting::task::for_signal("initial events to flush", rpc.flush()).await.unwrap();
    session.disconnected();
    drop((link, server));
    let (a, b) = peers(&caller, &owner).await;
    let _replacement = serve(b);
    let link = connection(a).start().unwrap();
    session.authenticated(link.channel()).unwrap();
    for chat in 1..=CHATS as u64 {
        rpc.publish(RunsService::events(chat), chat).unwrap();
    }
    waiting::task::for_signal("replacement events to flush", rpc.flush()).await.unwrap();
    assert_eq!(client.attachment(7).await.unwrap(), 7);
    drop(watches);
}

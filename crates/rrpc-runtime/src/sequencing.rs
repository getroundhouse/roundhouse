use std::time::Duration;

use rrpc::{Context, Domain, Error, Link, OperationId, Reply, Result, encode};
use tokio::sync::mpsc;

use crate::tests::channel;
use crate::{Limits, Server, Session};

struct Screen;
impl Domain for Screen {
    type Key = u64;

    const NAME: &'static str = "screen";
}

#[rrpc::service]
trait Draw {
    #[rpc(timeout = Duration::from_secs(5), retry = never, ordering = Screen(id))]
    fn draw(id: u64) -> Command<()>;

    #[rpc(timeout = Duration::from_secs(5), retry = deduplicated, key = sequence, ordering = Screen(id))]
    fn clear(id: u64, sequence: u64) -> Command<u64>;
}

#[rrpc::protocol]
trait Paint: Draw {}

struct Canvas(mpsc::Sender<u64>, std::sync::Arc<tokio::sync::Notify>);

impl Draw for Canvas {
    async fn draw(&self, _: Context, id: u64) -> Result<Reply<()>> {
        self.0.send(id).await.unwrap();
        self.1.notified().await;
        Ok(Reply::new(()))
    }

    async fn clear(&self, _: Context, id: u64, _: u64) -> Result<Reply<u64>> {
        self.0.send(id).await.unwrap();
        Ok(Reply::new(id))
    }
}

fn setup() -> (Session, DrawClient, mpsc::Receiver<u64>, std::sync::Arc<tokio::sync::Notify>) {
    let (transport, mut peer) = channel();
    let (tx, rx) = mpsc::channel(5);
    let gate = std::sync::Arc::new(tokio::sync::Notify::new());
    let server = Server::new(Paint::server(Canvas(tx, gate.clone())), Limits::default());
    tokio::spawn(async move {
        while let Some(pipe) = peer.recv().await {
            let server = server.clone();
            tokio::spawn(async move {
                let _ = server.serve(pipe).await;
            });
        }
    });
    let session = Session::new(transport, Limits::default());
    (session.clone(), DrawClient::new(Paint::client(session)), rx, gate)
}

#[tokio::test(start_paused = true)]
async fn a_key_orders_different_methods_without_blocking_another_key() {
    let (_session, c, mut seen, gate) = setup();
    let first = tokio::spawn({
        let c = c.clone();
        async move { c.draw(9).await }
    });
    assert_eq!(seen.recv().await, Some(9));
    let second = tokio::spawn({
        let c = c.clone();
        async move { c.clear(9, 1).await }
    });
    assert_eq!(c.clear(8, 2).await.unwrap().value, 8);
    assert_eq!(seen.recv().await, Some(8));
    assert!(seen.try_recv().is_err());
    gate.notify_one();
    assert!(first.await.unwrap().is_ok());
    assert_eq!(second.await.unwrap().unwrap().value, 9);
    assert_eq!(seen.recv().await, Some(9));
}

#[tokio::test(start_paused = true)]
async fn a_key_cannot_be_substituted_in_a_prepared_call_or_on_the_wire() {
    let (session, c, mut seen, _gate) = setup();
    let p = c.prepare_clear(5, 15).unwrap();
    let id: OperationId = p.id().clone();
    assert!(matches!(c.prepare_clear_with(id.clone(), 5, 16), Err(Error::Conflict)));
    let mut request =
        Paint::client(session.clone()).request("Draw.clear", encode((5u64, 16u64)).unwrap(), None).unwrap();
    request.id = Some(id);
    assert!(matches!(session.exchange(request).await, Err(Error::Conflict)));
    assert!(seen.try_recv().is_err());
}

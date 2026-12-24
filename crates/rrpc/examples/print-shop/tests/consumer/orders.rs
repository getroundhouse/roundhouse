//! The desk accepts an order and its first page together. Printing happens later.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc::{AtRevision, Context, HandlerResult};
use rrpc_runtime::Session;
use uuid::Uuid;

use super::transport::local;

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct OrderId(pub(super) [u8; 16]);

impl OrderId {
    pub(super) fn new() -> Self {
        Self(*Uuid::new_v4().as_bytes())
    }
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
enum Create {
    #[n(1)]
    Created(#[n(1)] AtRevision<OrderId>),
    #[n(2)]
    AlreadyExists,
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
enum Append {
    #[n(1)]
    Queued(#[n(1)] AtRevision<OrderId>),
    #[n(2)]
    Changed,
    #[n(3)]
    Missing,
}

// Only the desk's local edit needs to finish within the interactive budget.
const EDIT: Duration = Duration::from_secs(3);

#[rrpc::service]
trait Orders {
    #[rpc(timeout = EDIT)]
    fn create(id: OrderId, first: String) -> Command<Create>;

    #[rpc(timeout = EDIT)]
    fn append(order: AtRevision<OrderId>, page: String) -> Command<Append>;

    #[rpc(timeout = EDIT)]
    fn pages(id: OrderId) -> Query<Option<AtRevision<Vec<String>>>>;
}

#[rrpc::protocol]
trait Counter: Orders {}

#[derive(Clone, Default)]
struct Desk(Arc<Mutex<HashMap<OrderId, Pages>>>);

type Pages = AtRevision<Vec<String>>;

impl Orders for Desk {
    fn create(&self, cx: Context, id: OrderId, first: String) -> impl Future<Output = HandlerResult<Create>> {
        let mut orders = self.0.lock();
        let Entry::Vacant(slot) = orders.entry(id) else {
            return ready(cx.reply(Create::AlreadyExists));
        };
        let pages = slot.insert(AtRevision { revision: 1, value: vec![first] });
        ready(cx.reply(Create::Created(AtRevision { value: id, revision: pages.revision })))
    }

    fn append(
        &self,
        cx: Context,
        order: AtRevision<OrderId>,
        page: String,
    ) -> impl Future<Output = HandlerResult<Append>> {
        let mut orders = self.0.lock();
        let Some(pages) = orders.get_mut(&order.value) else {
            return ready(cx.reply(Append::Missing));
        };
        if pages.revision != order.revision {
            return ready(cx.reply(Append::Changed));
        }
        pages.value.push(page);
        pages.revision += 1;
        ready(cx.reply(Append::Queued(AtRevision { value: order.value, revision: pages.revision })))
    }

    fn pages(&self, cx: Context, id: OrderId) -> impl Future<Output = HandlerResult<Option<Pages>>> {
        ready(cx.reply(self.0.lock().get(&id).cloned()))
    }
}

fn connect(desk: Desk) -> (Session, OrdersClient) {
    let session = local(Counter::server(desk));
    let client = OrdersClient::new(session.client());
    (session, client)
}

#[tokio::test]
async fn the_caller_chooses_an_id_that_can_only_be_claimed_once() {
    let desk = Desk::default();
    let (_first_session, first) = connect(desk.clone());
    let id = OrderId::new();
    assert_eq!(first.pages(id).await.unwrap(), None);
    assert!(matches!(first.create(id, "Cover".into()).await, Ok(Create::Created(_))));

    let (_second_session, second) = connect(desk);
    assert_eq!(second.create(id, "Another cover".into()).await, Ok(Create::AlreadyExists));
    assert_eq!(second.pages(id).await.unwrap().unwrap().value, ["Cover"]);
}

#[tokio::test]
async fn dependent_edits_use_the_previous_reply_and_a_stale_edit_leaves_the_queue_alone() {
    let desk = Desk::default();
    let (_client_session, client) = connect(desk.clone());
    let (_other_session, other) = connect(desk);
    let id = OrderId::new();
    let Create::Created(order) = client.create(id, "Cover".into()).await.unwrap() else { panic!() };
    assert_eq!(order.value, id);
    let Append::Queued(next) = client.append(order, "First".into()).await.unwrap() else { panic!() };
    let Append::Queued(last) = client.append(next, "Last".into()).await.unwrap() else { panic!() };

    assert_eq!(other.append(next, "Stale".into()).await, Ok(Append::Changed));
    let current = other.pages(id).await.unwrap().unwrap();
    assert_eq!(current.revision, last.revision);
    assert_eq!(current.value, ["Cover", "First", "Last"]);
    assert_eq!(last.revision, 3);
}

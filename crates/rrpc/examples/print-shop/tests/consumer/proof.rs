//! A reader can display the page being edited while earlier pages load.

use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use rrpc::{AtRevision, Change, Context, Error, Feed, HandlerResult, Result, Update};
use tokio::sync::{Mutex, RwLock, watch};

use super::transport::local;

// The page query and the first preview each have an independent interactive budget.
const READ: Duration = Duration::from_secs(3);
const PAGE_SIZE: usize = 20;

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Page {
    #[n(1)]
    number: u32,
    #[n(2)]
    text: String,
}

#[rrpc::service]
trait Proofs {
    #[subscription]
    fn preview() -> Live<Page, Page>;

    #[rpc(timeout = READ)]
    fn history(before: u32) -> Query<Vec<Page>>;

    #[subscription]
    fn manuscript() -> Snapshot<Vec<Page>>;
}

#[rrpc::protocol(subscription_open_timeout = READ, subscription_read_timeout = READ)]
trait Reader: Proofs {}

struct Book {
    preview: watch::Sender<AtRevision<Page>>,
    bound: Arc<RwLock<Vec<Page>>>,
}

impl Proofs for Book {
    fn preview(&self, _: Context) -> impl Future<Output = Result<Feed<Page, Page>>> {
        let mut updates = self.preview.subscribe();
        let initial = updates.borrow_and_update().clone();
        let updates = Arc::new(Mutex::new(updates));
        ready(Ok(Feed::new(initial.value, initial.revision).follow(move || {
            let updates = updates.clone();
            async move {
                let mut latest = updates.lock().await;
                latest.changed().await.map_err(|_| Error::Disconnected)?;
                let page = latest.borrow_and_update().clone();
                Ok(Change::Value { value: page.value, through: page.revision })
            }
        })))
    }

    async fn history(&self, cx: Context, before: u32) -> HandlerResult<Vec<Page>> {
        let pages = self.bound.read().await;
        let end = pages.partition_point(|page| page.number < before);
        cx.reply(pages[end.saturating_sub(PAGE_SIZE)..end].to_vec())
    }

    fn manuscript(&self, _: Context) -> impl Future<Output = Result<Feed<Vec<Page>, ()>>> {
        let bound = self.bound.clone();
        let preview = self.preview.clone();
        ready(Ok(Feed::deferred(async move {
            let pages = bound.read().await;
            let draft = preview.borrow().clone();
            let mut pages = pages.clone();
            pages.push(draft.value);
            Ok((pages, draft.revision))
        })))
    }
}

fn page(number: u32, text: &str) -> Page {
    Page { number, text: text.into() }
}

#[tokio::test(start_paused = true)]
async fn the_live_page_keeps_updating_while_earlier_pages_load() {
    let (preview, _) = watch::channel(AtRevision { value: page(3, "Draft"), revision: 41 });
    let bound = Arc::new(RwLock::new(vec![page(1, "Cover"), page(2, "Contents")]));
    let book = Book { preview: preview.clone(), bound: bound.clone() };
    let busy = bound.write().await;
    let session = local(Reader::server(book));
    let client = ProofsClient::new(session.client());
    let mut live = client.preview().watch().await.unwrap();
    let mut displayed = BTreeMap::from([(live.initial.number, live.initial.text.clone())]);

    // The page number is the boundary in the book. The watch revision only tracks edits.
    let history = client.history(live.initial.number).enqueue().unwrap();
    preview.send_replace(AtRevision { value: page(3, "Revised"), revision: 42 });
    let Update::Value(current) = live.next().await.unwrap() else { panic!() };
    displayed.insert(current.number, current.text);
    assert_eq!(displayed[&3], "Revised");
    assert_eq!(live.through(), 42);

    drop(busy);
    for page in history.await.unwrap() {
        displayed.insert(page.number, page.text);
    }
    assert_eq!(displayed.into_values().collect::<Vec<_>>(), ["Cover", "Contents", "Revised"]);
    assert_eq!(client.history(2).await.unwrap(), [page(1, "Cover")]);
    let complete = client.manuscript().snapshot().await.unwrap();
    assert_eq!(complete, [page(1, "Cover"), page(2, "Contents"), page(3, "Revised")]);
}

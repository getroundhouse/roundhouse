use rrpc::{AtRevision, Change, Error, Feed, Message};
use tokio::sync::watch;

/// A value a subscription starts with and follows. A reader can miss one that's replaced at once.
pub(crate) struct Published<T>(watch::Sender<AtRevision<T>>);

impl<T: Message + Clone + Sync> Published<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(watch::Sender::new(AtRevision { value, revision: 1 }))
    }

    pub(crate) fn set(&self, value: T) {
        self.0.send_modify(|now| *now = AtRevision { value, revision: now.revision + 1 });
    }

    pub(crate) fn get(&self) -> T {
        self.0.borrow().value.clone()
    }

    pub(crate) fn is_followed(&self) -> bool {
        self.0.receiver_count() > 0
    }

    pub(crate) fn feed(&self) -> Feed<T, T> {
        let mut values = self.0.subscribe();
        let AtRevision { value, revision } = values.borrow_and_update().clone();
        Feed::new(value, revision).follow(Changes(values))
    }
}

struct Changes<T>(watch::Receiver<AtRevision<T>>);

impl<T: Message + Clone + Sync> rrpc::FeedSource<T> for Changes<T> {
    async fn next(&mut self) -> rrpc::Result<Change<T>> {
        self.0.changed().await.map_err(|_| Error::Disconnected)?;
        let AtRevision { value, revision: through } = self.0.borrow_and_update().clone();
        Ok(Change::Value { value, through })
    }
}

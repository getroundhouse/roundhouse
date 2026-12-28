use rrpc::{Change, Error, Feed, FeedSource, Message};
use tokio::sync::watch;

pub(super) fn follow<T: Message + Clone + Sync>(mut changes: watch::Receiver<(u64, T)>) -> Feed<T, T> {
    let (through, current) = changes.borrow_and_update().clone();
    Feed::new(current, through).follow(Progress(changes))
}

struct Progress<T>(watch::Receiver<(u64, T)>);

impl<T: Message + Clone + Sync> FeedSource<T> for Progress<T> {
    async fn next(&mut self) -> rrpc::Result<Change<T>> {
        self.0.changed().await.map_err(|_| Error::Disconnected)?;
        let (through, value) = self.0.borrow_and_update().clone();
        Ok(Change::Value { value, through })
    }
}

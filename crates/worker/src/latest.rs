//! What a watch last read, for whoever follows it. A follower that falls behind gets only the newest.

use rrpc::{Error, Result};
use tokio::sync::watch;

pub(crate) struct Latest<T> {
    held: watch::Sender<T>,
    told: bool,
}

pub(crate) struct Following<T> {
    held: watch::Receiver<T>,
    readings: u64,
}

pub(crate) fn latest<T: Default>() -> (Latest<T>, Following<T>) {
    let (held, following) = watch::channel(T::default());
    (Latest { held, told: false }, Following { held: following, readings: 0 })
}

impl<T: PartialEq> Latest<T> {
    /// Followers hear of the first whatever it is, and then of each that differs from the last.
    pub(crate) fn tell(&mut self, read: T) {
        let first = !std::mem::replace(&mut self.told, true);
        self.held.send_if_modified(|held| {
            let news = first || *held != read;
            if news {
                *held = read;
            }
            news
        });
    }

    /// Resolves once nobody follows it.
    pub(crate) fn unfollowed(&self) -> impl Future<Output = ()> + Send + use<T>
    where
        T: Send + Sync + 'static,
    {
        let held = self.held.clone();
        async move { held.closed().await }
    }
}

impl<T: Clone> Following<T> {
    /// The newest since the last, and how many have been taken. An error once the watch has ended.
    pub(crate) async fn next(&mut self) -> Result<(T, u64)> {
        self.held.changed().await.map_err(|_| Error::Unavailable)?;
        self.readings += 1;
        Ok((self.held.borrow_and_update().clone(), self.readings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_follower_hears_of_the_first_whatever_it_is_and_then_only_the_newest_that_differs() {
        let (mut latest, mut following) = latest::<Option<u8>>();

        latest.tell(None);
        let first = following.next().await;
        latest.tell(None);
        latest.tell(Some(1));
        latest.tell(Some(2));
        latest.tell(Some(2));
        let second = following.next().await;
        drop(latest);

        assert_eq!((first, second), (Ok((None, 1)), Ok((Some(2), 2))));
        assert_eq!(following.next().await, Err(Error::Unavailable));
    }
}

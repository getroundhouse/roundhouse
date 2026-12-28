//! What a call to a worker carries that's too big for its frame. The hub holds it, and the worker reads it from there
//! while it handles the call.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::worker::held_files::{Held, HeldBytes, NotHeld};
use rrpc::{Admission, Feed, Message};

use super::WorkerLink;
use super::calls::failed;

/// What a worker can read of its hub on one connection.
#[derive(Default)]
pub(crate) struct HeldValues {
    next: AtomicU64,
    values: Arc<Mutex<HashMap<u64, HeldBytes>>>,
}

/// Withdraws the value when it's dropped, so keep it until the worker has answered.
#[must_use]
pub(crate) struct Offer {
    id: u64,
    values: Arc<Mutex<HashMap<u64, HeldBytes>>>,
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.values.lock().remove(&self.id);
    }
}

impl HeldValues {
    pub(super) fn hold<T: Message>(&self, value: T) -> rrpc::Result<(Held<T>, Offer)> {
        let bytes = HeldBytes(rrpc::encode(value)?);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.values.lock().insert(id, bytes);
        Ok((Held::new(id), Offer { id, values: self.values.clone() }))
    }

    /// Lets go of the value, since a worker reads each once.
    pub(crate) fn read(&self, id: u64) -> Admission<Feed<HeldBytes, ()>, NotHeld> {
        match self.values.lock().remove(&id) {
            Some(bytes) => Admission::Accepted(Feed::new(bytes, 0)),
            None => Admission::Refused(NotHeld::Withdrawn),
        }
    }
}

impl WorkerLink {
    /// Holds `value` for one call on this link, which carries the [`Held`] in its place.
    pub(crate) fn hold<T: Message>(&self, value: T) -> Result<(Held<T>, Offer), ApiError> {
        self.state().held.hold(value).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_value_is_read_once_and_only_while_its_offer_is_kept() {
        let values = HeldValues::default();
        let (first, first_offer) = values.hold("first".to_owned()).unwrap();
        let (second, second_offer) = values.hold("second".to_owned()).unwrap();

        drop(first_offer);
        let withdrawn = values.read(first.id());
        let read = values.read(second.id());
        let again = values.read(second.id());
        drop(second_offer);

        assert!(matches!(withdrawn, Admission::Refused(NotHeld::Withdrawn)));
        let Admission::Accepted(feed) = read else { panic!("the second is held") };
        let rrpc::Response::Feed { initial, .. } = feed.response().unwrap() else { panic!("a feed with its value") };
        let HeldBytes(bytes) = rrpc::decode(&initial).unwrap();
        assert_eq!(rrpc::decode::<String>(&bytes).unwrap(), "second");
        assert!(matches!(again, Admission::Refused(NotHeld::Withdrawn)));
    }
}

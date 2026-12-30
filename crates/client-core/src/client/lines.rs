//! Reserve a turn on the caller's thread so background jobs for the same chat run in submission order.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};
use protocol::model::ChatId;

/// A chat with nothing in line has no entry.
#[derive(Default)]
pub(super) struct Lines {
    lines: Mutex<HashMap<ChatId, Line>>,
    moved: Condvar,
}

#[derive(Default)]
struct Line {
    next: u64,
    first: u64,
    left_early: BTreeSet<u64>,
    #[cfg(any(test, feature = "testing"))]
    waiters: usize,
}

/// Dropping a place releases it even if its job fails or never starts.
pub(crate) struct Place {
    lines: Arc<Lines>,
    chat_id: ChatId,
    number: u64,
}

impl Lines {
    pub(super) fn join(self: &Arc<Self>, chat_id: &ChatId) -> Place {
        let mut lines = self.lines.lock();
        let line = lines.entry(chat_id.clone()).or_default();
        let number = line.next;
        line.next += 1;
        Place { lines: self.clone(), chat_id: chat_id.clone(), number }
    }

    pub(super) fn holds(&self, chat_id: &ChatId) -> bool {
        self.lines.lock().contains_key(chat_id)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn waiters(&self, chat_id: &ChatId) -> usize {
        self.lines.lock().get(chat_id).map_or(0, |line| line.waiters)
    }
}

impl Place {
    pub(crate) fn wait_turn(&self) {
        let mut lines = self.lines.lines.lock();
        while !Self::is_turn_in(&lines, &self.chat_id, self.number) {
            Self::note_waiter(&mut lines, &self.chat_id, 1);
            self.lines.moved.wait(&mut lines);
            Self::note_waiter(&mut lines, &self.chat_id, -1);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    fn note_waiter(lines: &mut HashMap<ChatId, Line>, chat_id: &ChatId, delta: isize) {
        if let Some(line) = lines.get_mut(chat_id) {
            line.waiters = line.waiters.saturating_add_signed(delta);
        }
    }

    #[cfg(not(any(test, feature = "testing")))]
    fn note_waiter(_lines: &mut HashMap<ChatId, Line>, _chat_id: &ChatId, _delta: isize) {}

    fn is_turn_in(lines: &HashMap<ChatId, Line>, chat_id: &ChatId, number: u64) -> bool {
        lines.get(chat_id).is_none_or(|line| line.first == number)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut lines = self.lines.lines.lock();
        if let Some(line) = lines.get_mut(&self.chat_id) {
            line.left_early.insert(self.number);
            while line.left_early.remove(&line.first) {
                line.first += 1;
            }
            if line.first == line.next {
                lines.remove(&self.chat_id);
            }
        }
        drop(lines);
        self.lines.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_turn(place: &Place) -> bool {
        Place::is_turn_in(&place.lines.lines.lock(), &place.chat_id, place.number)
    }

    #[test]
    fn each_place_waits_for_every_one_before_it_in_its_own_chat() {
        let lines = Arc::new(Lines::default());
        let first = lines.join(&"s".into());
        let second = lines.join(&"s".into());
        let elsewhere = lines.join(&"t".into());

        assert!(is_turn(&first) && is_turn(&elsewhere), "another chat's line waits only for that chat's");
        assert!(!is_turn(&second));
        drop(first);
        assert!(is_turn(&second));
    }

    #[test]
    fn a_place_that_leaves_early_holds_up_nobody() {
        let lines = Arc::new(Lines::default());
        let first = lines.join(&"s".into());
        let second = lines.join(&"s".into());
        let third = lines.join(&"s".into());

        drop(second);
        assert!(!is_turn(&third), "still behind the first");
        drop(first);

        assert!(is_turn(&third));
        drop(third);
        assert!(lines.lines.lock().is_empty(), "an empty line is forgotten");
    }

    #[test]
    fn waiting_for_a_turn_ends_when_the_place_before_leaves() {
        let lines = Arc::new(Lines::default());
        let first = lines.join(&"s".into());
        let second = lines.join(&"s".into());
        let (turned, turn) = flume::bounded(1);

        let waiting = std::thread::spawn(move || {
            second.wait_turn();
            turned.send(()).unwrap();
        });
        drop(first);

        turn.recv_timeout(waiting::LIMIT).expect("the second never got its turn");
        waiting.join().unwrap();
    }
}

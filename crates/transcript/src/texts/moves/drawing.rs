use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::RangeBounds;

use super::super::{Of, Store, TextAt, TextKey, Texts};

/// How many texts the end of the chat drew, and doesn't draw now, it keeps for their records.
const LEFT_AT_THE_END: usize = 8;

/// Each place has one text, which was last drawn there, and a text is drawn in one place a frame, as a debug build
/// checks.
#[derive(Default)]
pub(in super::super) struct Places {
    pub(super) last: HashMap<TextKey, Drawn>,
    pub(super) now: BTreeMap<TextAt, TextKey>,
}

#[derive(Clone, Copy)]
pub(super) struct Drawn {
    pub(super) at: TextAt,
    pub(super) frame: u64,
}

impl Places {
    pub(in super::super) fn place(&mut self, id: &TextKey, at: TextAt, frame: u64) {
        if let Some(was) = self.last.insert(id.clone(), Drawn { at, frame }) {
            debug_assert!(
                was.at == at || was.frame < frame,
                "{id:?} is drawn at {:?} and at {at:?} in one frame, so the two would take turns being it",
                was.at
            );
            if was.at != at && self.now.get(&was.at) == Some(id) {
                self.now.remove(&was.at);
            }
        }
        if let Some(other) = self.now.insert(at, id.clone()).filter(|other| other != id) {
            debug_assert!(
                self.last.get(&other).is_none_or(|other| other.frame < frame),
                "{other:?} and {id:?} are both drawn at {at:?} in one frame, so they'd take turns being there"
            );
        }
    }

    pub(in super::super) fn of(&self, id: &TextKey) -> Option<TextAt> {
        let at = self.last.get(id)?.at;
        (self.now.get(&at) == Some(id)).then_some(at)
    }

    #[cfg(test)]
    pub(in super::super) fn at(&self, at: &TextAt) -> Option<&TextKey> {
        self.now.get(at)
    }

    pub(in super::super) fn within(
        &self,
        range: impl RangeBounds<TextAt>,
    ) -> impl DoubleEndedIterator<Item = (&TextAt, &TextKey)> {
        self.now.range(range)
    }

    /// Whether or not another has taken its place since.
    pub(in super::super) fn last_at(&self, id: &TextKey) -> Option<TextAt> {
        self.last.get(id).map(|drawn| drawn.at)
    }

    pub(in super::super) fn last_drawn(&self, id: &TextKey) -> Option<u64> {
        self.last.get(id).map(|drawn| drawn.frame)
    }

    /// It's kept, by where it was last drawn.
    pub(in super::super) fn leave(&mut self, at: &TextAt) {
        self.now.remove(at);
    }

    pub(in super::super) fn retain(&mut self, keep: impl Fn(&TextAt) -> bool) {
        self.last.retain(|_, drawn| keep(&drawn.at));
        // The text at each place was last drawn there, so it goes with the place.
        self.now.retain(|at, _| keep(at));
    }

    /// Lets go of those the end of the chat doesn't draw now, but for the [`LEFT_AT_THE_END`] it drew most recently and
    /// those `held`.
    pub(in super::super) fn keep_few_left_at_the_end(
        &mut self,
        hidden: &HashSet<TextKey>,
        held: impl Fn(&TextAt) -> bool,
    ) {
        let left_there = |(id, drawn): &(&TextKey, &Drawn)| {
            drawn.at.of == Of::Tail && !held(&drawn.at) && (hidden.contains(*id) || self.of(id).is_none())
        };
        let mut left: Vec<(u64, TextAt, TextKey)> =
            self.last.iter().filter(left_there).map(|(id, drawn)| (drawn.frame, drawn.at, id.clone())).collect();
        // Those left in one frame by where they were, so which go doesn't hang on the order a map holds them in.
        left.sort_unstable_by_key(|(frame, at, _)| Reverse((*frame, *at)));
        for (_, _, id) in left.into_iter().skip(LEFT_AT_THE_END) {
            if let Some(drawn) = self.last.remove(&id)
                && self.now.get(&drawn.at) == Some(&id)
            {
                self.now.remove(&drawn.at);
            }
        }
    }
}

impl Store {
    pub(in super::super) fn placed(&mut self, id: &TextKey, at: TextAt) {
        let frame = self.frame;
        self.places.place(id, at, frame);
    }
}

impl Texts {
    pub(crate) fn place_of(&self, id: &TextKey) -> Option<TextAt> {
        self.0.borrow().places.of(id)
    }

    /// Whether or not another has taken its place since, which is where it's kept for.
    pub(crate) fn last_drawn_at(&self, id: &TextKey) -> Option<TextAt> {
        self.0.borrow().places.last_at(id)
    }
}

#[cfg(test)]
impl TextKey {
    pub(crate) fn named(name: impl Into<gpui_kit::SharedString>) -> Self {
        Self(gpui_kit::ElementId::Name(name.into()))
    }

    pub(crate) fn of(at: TextAt) -> Self {
        Self::named(format!("{at:?}"))
    }
}

#[cfg(test)]
impl Texts {
    pub(crate) fn drawn_as(&self, id: &TextKey, at: TextAt, text: &str) {
        self.0.borrow_mut().placed(id, at);
        self.parsed(id, text, at.of, super::super::Taken::Standard, None);
    }

    pub(crate) fn said_as(&self, id: &TextKey, at: TextAt, said: &str) {
        let mut store = self.0.borrow_mut();
        store.placed(id, at);
        store.texts.insert(id.clone(), super::super::Text::Plain { said: said.to_owned().into() });
    }

    pub(crate) fn drawn_at(&self, at: TextAt, text: &str) {
        self.drawn_as(&TextKey::of(at), at, text);
    }

    pub(crate) fn known_at(&self, at: TextAt) -> Option<TextKey> {
        self.0.borrow().places.at(&at).cloned()
    }

    pub(crate) fn keeps(&self, id: &TextKey) -> bool {
        self.0.borrow().texts.contains_key(id)
    }
}

use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

use gpui_kit::{App, Pixels, Window, px};
use look::motion::Sliding;

/// Each row's place, by what the row shows, `K`. Kept by the app rather than the list, which is made again for each
/// frame.
pub(crate) struct Places<K> {
    rows: HashMap<K, Place>,
}

impl<K> Default for Places<K> {
    fn default() -> Self {
        Self { rows: HashMap::new() }
    }
}

pub(crate) struct Arrangement {
    pub(crate) places: Rc<[Pixels]>,
    /// Where each row has got to on its way to its place.
    pub(crate) drawn: Rc<[Pixels]>,
    pub(crate) moving: Rc<[bool]>,
    pub(crate) end: Pixels,
}

struct Place {
    top: Pixels,
    now: Sliding,
}

impl<K: Clone + Eq + Hash> Places<K> {
    /// Slides each row to its place from wherever it has got to, so one turned back partway doesn't jump. A row that
    /// wasn't there before is at its place at once, and one that has gone is forgotten, so one that comes back later
    /// doesn't slide in.
    pub(crate) fn arrange(
        &mut self,
        rows: impl IntoIterator<Item = (K, Pixels)>,
        window: &mut Window,
        cx: &App,
    ) -> Arrangement {
        let (mut top, mut at_rest, mut drawn, mut moving) = (px(0.0), Vec::new(), Vec::new(), Vec::new());
        let mut placed = HashMap::with_capacity(self.rows.len());
        for (id, height) in rows {
            let place = match self.rows.remove(&id) {
                Some(mut place) if place.top != top => {
                    place.now.go(f32::from(top), cx);
                    place.top = top;
                    place
                }
                Some(place) => place,
                None => Place { top, now: Sliding::at(f32::from(top)) },
            };
            at_rest.push(place.top);
            drawn.push(px(place.now.draw(window, cx)));
            moving.push(place.now.moving(cx));
            placed.insert(id, place);
            top += height;
        }
        self.rows = placed;
        Arrangement { places: at_rest.into(), drawn: drawn.into(), moving: moving.into(), end: top }
    }

    /// Start a released group at the same offset from its slot for every row that belonged to it.
    pub(crate) fn slide_back(&mut self, group: &std::ops::Range<Pixels>, off: Pixels, cx: &App) {
        for place in self.rows.values_mut().filter(|p| group.contains(&p.top)) {
            place.now = Sliding::at(f32::from(place.top + off));
            place.now.go(f32::from(place.top), cx);
        }
    }

    /// Forgets where each row has got to, so each is at its place at once the next time the list is drawn.
    pub(crate) fn forget(&mut self) {
        self.rows.clear();
    }
}

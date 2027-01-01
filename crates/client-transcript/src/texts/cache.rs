use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;
use std::sync::Arc;

use ::transcript::markdown::images_apart;
use at::{Among, Of, Place, TextAt};
use client_core::transcript_log::TranscriptLog;
use element::ProseElement;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, SharedString, Task};
use moves::Places;
use parse::{Leaf, Parsed};

use super::{Draws, PlainText, Written, at, dimming, element, moves, parse};
use crate::selection::Selection;

/// Parsing takes about 0.1 ms a KB of prose on the main thread, and 0.35 ms a KB of a list, so this takes under 1.5 ms.
pub(super) const AT_ONCE: usize = 4 * 1024;

pub(super) struct Drawing {
    pub(super) of: Of,
    pub(super) these: HashSet<TextAt>,
    pub(super) nested: HashMap<usize, usize>,
}

/// Stays the same as a text moves, as a reply does from being written to its record, since `find::view_id` makes it so.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextKey(pub(super) ElementId);

/// A copy reads the texts between a selection's ends from here, drawn or not. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Texts(pub(super) Rc<RefCell<Store>>);

type Redrawn = Rc<dyn Fn(Of, &mut App)>;

pub(super) struct Store {
    pub(super) redrawn: Redrawn,
    pub(super) texts: HashMap<TextKey, Text>,
    pub(super) places: Places,
    /// Kept, but not drawn by their rows now, such as a thought that's been closed. A copy leaves them out.
    pub(super) hidden: HashSet<TextKey>,
    pub(super) frame: u64,
    pub(super) parses: u32,
    awaiting_parse: bool,
    pub(super) in_row: Option<Drawing>,
    pub(super) dims: dimming::Dims,
}

pub(super) enum Text {
    /// With the blocks it's drawn from.
    Parsed { parsed: Rc<Parsed> },
    /// A short text not drawn lately, without its blocks, which it's parsed for again when it's next drawn.
    Read { leaves: Arc<[Leaf]> },
    /// On another thread, by a task that stops when this drops. Until it's in, it's drawn as `was`, if it was parsed
    /// before, and a copy has that, or else `read`.
    Parsing { source: String, was: Option<Rc<Parsed>>, read: Option<Arc<[Leaf]>>, _task: Task<()> },
    /// Not parsed.
    Plain { said: PlainText },
}

impl Text {
    pub(super) fn parsing(&self) -> Option<&str> {
        match self {
            Text::Parsing { source, .. } => Some(source),
            Text::Parsed { .. } | Text::Read { .. } | Text::Plain { .. } => None,
        }
    }

    pub(super) fn leaves(&self) -> Option<Leaves> {
        match self {
            Text::Parsed { parsed, .. } | Text::Parsing { was: Some(parsed), .. } => {
                Some(Leaves::Markdown(parsed.leaves.clone()))
            }
            Text::Read { leaves } | Text::Parsing { was: None, read: Some(leaves), .. } => {
                Some(Leaves::Markdown(leaves.clone()))
            }
            Text::Plain { said } => Some(Leaves::Plain(said.clone())),
            Text::Parsing { was: None, read: None, .. } => None,
        }
    }

    pub(super) fn was(&self) -> Option<Rc<Parsed>> {
        match self {
            Text::Parsed { parsed, .. } => Some(parsed.clone()),
            Text::Parsing { was, .. } => was.clone(),
            Text::Read { .. } | Text::Plain { .. } => None,
        }
    }
}

/// Leaf by leaf, which the bytes of a place in it count in. Cheap to clone.
#[derive(Clone)]
pub(crate) enum Leaves {
    /// Each image or reference is an [`ATOM`](super::ATOM), which a copy and find have as what it says.
    Markdown(Arc<[Leaf]>),
    /// One leaf with tabs as drawn. It has no images, so an [`ATOM`](super::ATOM) in it is a character it says.
    Plain(PlainText),
}

impl Leaves {
    pub(crate) fn leaf(&self, leaf: u64) -> Option<&str> {
        let leaf = usize::try_from(leaf).ok()?;
        match self {
            Leaves::Markdown(leaves) => leaves.get(leaf).map(Leaf::shows),
            Leaves::Plain(said) => (leaf == 0).then_some(said.shown.as_ref()),
        }
    }

    pub(crate) fn last_leaf(&self) -> Option<u64> {
        let count = match self {
            Leaves::Markdown(leaves) => leaves.len(),
            Leaves::Plain(_) => 1,
        };
        u64::try_from(count.checked_sub(1)?).ok()
    }

    pub(crate) fn each(&self) -> impl Iterator<Item = &str> {
        let (markdown, plain) = match self {
            Leaves::Markdown(leaves) => (Some(leaves.iter().map(Leaf::shows)), None),
            Leaves::Plain(said) => (None, Some(said.shown.as_ref())),
        };
        markdown.into_iter().flatten().chain(plain)
    }
}

impl Store {
    /// Notes `known` as drawn at `place`, and says where that is. The next text a block nests is after those drawn so
    /// far in this drawing of the row.
    pub(super) fn noted(&mut self, known: &TextKey, place: Place) -> TextAt {
        let nested = self.in_row.as_ref().map(|mine| &mine.nested);
        let at = match place {
            Place::At(at) => at,
            Place::NextNested { seq, block } => {
                let drawn = nested.and_then(|nested| nested.get(&block)).copied().unwrap_or(0);
                TextAt { of: Of::Event(seq), block, among: Among::Nested(drawn) }
            }
        };
        let drawing = self.in_row.as_mut().map(|mine| {
            mine.these.insert(at);
            if matches!(place, Place::NextNested { .. }) {
                *mine.nested.entry(at.block).or_default() += 1;
            }
            mine.of
        });
        debug_assert_eq!(drawing, Some(at.of), "a text drawn outside what draws it is never hidden once it isn't");
        self.placed(known, at);
        at
    }
}

impl Texts {
    /// `redrawn` is told when a text parsed on another thread is in, so the row drawing it is measured again.
    pub(crate) fn new(redrawn: impl Fn(Of, &mut App) + 'static) -> Self {
        Self(Rc::new(RefCell::new(Store {
            redrawn: Rc::new(redrawn),
            texts: HashMap::new(),
            places: Places::default(),
            hidden: HashSet::new(),
            frame: 0,
            parses: 0,
            awaiting_parse: false,
            in_row: None,
            dims: dimming::Dims::default(),
        })))
    }

    pub(crate) fn new_frame(&self) {
        self.0.borrow_mut().frame_started();
    }

    /// Hides each of `of`'s texts it no longer draws, or for one a call nests, takes its place away, so a copy has only
    /// what's shown. Only its own texts are looked at, so a row costs the same however many the chat holds.
    pub(crate) fn drawing<T>(&self, of: Of, draw: impl FnOnce() -> T) -> T {
        let mine = Drawing { of, these: HashSet::new(), nested: HashMap::new() };
        let outer = self.0.borrow_mut().in_row.replace(mine);
        let drawn = draw();
        let mut store = self.0.borrow_mut();
        let these = std::mem::replace(&mut store.in_row, outer).map_or_default(|mine| mine.these);
        let Store { places, hidden, .. } = &mut *store;
        let mut left = Vec::new();
        for (at, id) in places.within(TextAt::first_of(of)..).take_while(|(at, _)| at.of == of) {
            if these.contains(at) {
                hidden.remove(id);
            } else if matches!(at.among, Among::Nested(_)) {
                // Its place is only its turn among those drawn, which it has none of now, and another may have a
                // later one that came before it.
                left.push(*at);
            } else {
                hidden.insert(id.clone());
            }
        }
        for at in left {
            places.leave(&at);
        }
        drawn
    }

    pub(crate) fn measuring<T>(&self, draw: impl FnOnce() -> T) -> (T, bool) {
        self.0.borrow_mut().awaiting_parse = false;
        let row = draw();
        (row, self.0.borrow().awaiting_parse)
    }

    /// Until a long text is parsed, it's what it was parsed as before, or nothing.
    pub(crate) fn draw(&self, selection: &Selection, written: &Written<'_>, draws: Draws) -> AnyElement {
        let known = TextKey(written.element.clone());
        let at = self.0.borrow_mut().noted(&known, written.at);
        // Only its own text has its images apart, since only that's drawn.
        let (source, shown) = match written.shown.map(|shown| (shown, images_apart(&written.text[..shown]))) {
            Some((shown, Cow::Borrowed(_))) => (Cow::Borrowed(written.text), Some(shown)),
            Some((shown, Cow::Owned(own))) => (Cow::Owned(format!("{own}{}", &written.text[shown..])), Some(own.len())),
            None => (images_apart(written.text), None),
        };
        let taken = draws.taken(selection.file_links.is_some());
        let (parsed, apart) = self.parsed(&known, &source, at.of, taken, shown);
        if parsed.is_none() {
            self.0.borrow_mut().awaiting_parse = true;
        }
        let marks = (parsed.as_ref().zip(written.found))
            .map_or_default(|(parsed, (id, find))| find.marks_in_leaves(id, &parsed.leaves));
        let dimmed = (written.dimmed_from.zip(parsed.as_ref()))
            .map(|(from, parsed)| self.0.borrow_mut().dims.at(&known, written.text, from, parsed));
        let (texts, selection) = (self.clone(), selection.clone());
        let area = written.area.clone();
        let (style, flow) = (written.style, written.flow);
        let marked = written.marked.clone();
        ProseElement {
            known,
            at,
            area,
            style,
            flow,
            text: parsed,
            apart,
            marks,
            marked,
            dimmed,
            draws,
            texts,
            selection,
        }
        .into_any_element()
    }

    /// Both ends included, as far as they've been parsed, but for those hidden.
    pub(crate) fn between(&self, from: TextAt, to: TextAt) -> Vec<(TextAt, Leaves)> {
        let store = self.0.borrow();
        let shown = store.places.within(from..=to).filter(|(_, id)| !store.hidden.contains(id));
        shown.filter_map(|(at, id)| Some((*at, store.texts.get(id)?.leaves()?))).collect()
    }

    /// `None` unless it's plain text or it's been parsed.
    pub(crate) fn leaves_of(&self, id: &TextKey) -> Option<Leaves> {
        self.0.borrow().texts.get(id)?.leaves()
    }

    /// Where the link `under` finds in a leaf of `id` leads.
    pub(crate) fn link(&self, id: &TextKey, leaf: u64, under: impl Fn(&Range<usize>) -> bool) -> Option<SharedString> {
        self.0.borrow().texts.get(id)?.was()?.link(leaf, under)
    }

    pub(crate) fn ends(&self) -> Option<(TextKey, TextKey)> {
        let store = self.0.borrow();
        let mut shown = store.places.within(..).map(|(_, id)| id).filter(|id| !store.hidden.contains(*id));
        let first = shown.next()?.clone();
        let last = shown.next_back().cloned().unwrap_or_else(|| first.clone());
        Some((first, last))
    }

    /// Lets go of the texts of events the log no longer has loaded, but for those in `selected`, so a copy still has
    /// them. The subagent tab's head and foot are kept with the tab, and the end of the chat keeps the few it drew most
    /// recently, as `moves` says.
    pub(crate) fn let_go(&self, log: &TranscriptLog, selected: Option<&RangeInclusive<TextAt>>) {
        let loaded = |at: &TextAt| match at.of {
            Of::Event(seq) => log.row_of(seq).is_some(),
            Of::Head | Of::Tail | Of::Foot | Of::Document(_) => true,
        };
        let held = |at: &TextAt| selected.is_some_and(|selected| selected.contains(at));
        let mut store = self.0.borrow_mut();
        let Store { texts, places, hidden, dims, .. } = &mut *store;
        places.retain(|at| loaded(at) || held(at));
        places.keep_few_left_at_the_end(hidden, held);
        texts.retain(|id, _| places.last_at(id).is_some());
        hidden.retain(|id| places.last_at(id).is_some());
        dims.keep(|id| texts.contains_key(id));
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn all_parsed(&self) -> bool {
        self.still_parsing() == 0
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn still_parsing(&self) -> usize {
        self.0.borrow().texts.values().filter(|text| matches!(text, Text::Parsing { .. })).count()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn sources(&self) -> Vec<String> {
        let store = self.0.borrow();
        (store.texts.values())
            .filter_map(|text| match text {
                Text::Parsed { parsed, .. } => Some(parsed.source.clone()),
                Text::Read { .. } | Text::Parsing { .. } | Text::Plain { .. } => None,
            })
            .collect()
    }
}

impl Texts {
    /// Keeps `leaves` as `element`'s text unless it's known, so a copy has it before it's drawn, as a document's blocks
    /// out of sight are. It's parsed when it's drawn.
    pub(crate) fn read_ahead(&self, element: ElementId, at: TextAt, leaves: Arc<[Leaf]>) {
        let known = TextKey(element);
        let mut store = self.0.borrow_mut();
        store.texts.entry(known.clone()).or_insert(Text::Read { leaves });
        if store.places.of(&known).is_none() {
            store.placed(&known, at);
        }
    }
}

#[cfg(test)]
impl Texts {
    pub(crate) fn without_redraws() -> Self {
        Self::new(|_, _| {})
    }
}

use std::rc::Rc;

use gpui_kit::App;

use super::super::parse::Again;
use super::super::{AT_ONCE, Of, Parsed, Taken, Text, TextKey, Texts, parse};

pub(in super::super) struct Apart {
    pub(super) source: String,
    pub(super) taken: Taken,
    pub(super) shown: Option<usize>,
    pub(super) was: Option<Rc<Parsed>>,
    pub(super) again: Option<Again>,
}

impl Texts {
    /// A short parse happens where it's drawn. A longer one is on another thread, drawn meanwhile as it was so it
    /// doesn't go blank, and no other is started for a text that goes on from it, so one going on faster than a parse
    /// ends is drawn as each comes in.
    ///
    /// Only a text at the end of the chat is parsed again from near its end, since that can differ from a whole parse,
    /// as [`parse::again`] says. Drawn anywhere else, one joined from such parses is parsed whole once, so it's drawn
    /// as it will be whenever it's parsed afresh.
    pub(in super::super) fn parsed(
        &self,
        id: &TextKey,
        source: &str,
        of: Of,
        taken: Taken,
        shown: Option<usize>,
    ) -> (Option<Rc<Parsed>>, Option<Apart>) {
        let can_go_on = of.can_go_on();
        let mut store = self.0.borrow_mut();
        let was = match store.texts.get(id) {
            Some(Text::Parsed { parsed })
                if parsed.source == source && parsed.taken == taken && (can_go_on || parsed.whole) =>
            {
                return (Some(parsed.clone()), None);
            }
            Some(Text::Parsing { source: parsing, was, .. }) if source.starts_with(parsing.as_str()) => {
                return (was.clone(), None);
            }
            Some(text) => text.was(),
            None => None,
        };
        let goes_on = |was: &&Parsed| can_go_on && was.taken == taken && source.starts_with(was.source.as_str());
        let again = was.as_deref().filter(goes_on).and_then(|was| parse::again(was, source));
        if again.map_or(source.len(), |again| source.len() - again.byte) > AT_ONCE {
            return (was.clone(), Some(Apart { source: source.to_owned(), taken, shown, was, again }));
        }
        let parsed = Rc::new(match (was, again) {
            (Some(was), Some(again)) => parse::gone_on(&was, again, source.to_owned()),
            _ => parse::parse_shown(source.to_owned(), taken, shown),
        });
        store.texts.insert(id.clone(), Text::Parsed { parsed: parsed.clone() });
        store.parsed_one();
        (Some(parsed), None)
    }

    /// Parses `apart`'s text in the background, unless what it says goes on from what's being parsed of it.
    pub(in super::super) fn parse_apart(&self, id: TextKey, apart: Apart, cx: &mut App) {
        let Apart { source, taken, shown, was, again } = apart;
        let mut store = self.0.borrow_mut();
        if store.texts.get(&id).is_some_and(|text| text.parsing().is_some_and(|parsing| source.starts_with(parsing))) {
            return;
        }
        let (weak, redrawn, given, known) = (Rc::downgrade(&self.0), store.redrawn.clone(), source.clone(), id.clone());
        let from = was.clone().zip(again);
        let seen = from.as_ref().map(|(was, again)| parse::seen_before(was, *again));
        let parsing = cx.spawn(async move |cx| {
            let background = cx.background_executor().clone();
            let rest = match (&from, seen) {
                (Some((_, again)), Some(seen)) => {
                    let (given, again) = (given.clone(), *again);
                    background.spawn(async move { parse::rest(&given, again, taken, seen) }).await
                }
                _ => None,
            };
            let parsed = match (from, rest) {
                (Some((was, again)), Some(rest)) => parse::joined(&was, again, given, rest),
                _ => background.spawn(async move { parse::parse_shown(given, taken, shown) }).await,
            };
            let Some(cell) = weak.upgrade() else { return };
            // What it replaces holds this task, which goes once it's done.
            let (_was, place) = {
                let mut store = cell.borrow_mut();
                if store.texts.get(&known).and_then(Text::parsing) != Some(parsed.source.as_str()) {
                    return;
                }
                let place = store.places.of(&known);
                (store.texts.insert(known, Text::Parsed { parsed: Rc::new(parsed) }), place)
            };
            if let Some(at) = place {
                cx.update(|cx| redrawn(at.of, cx));
            }
        });
        let read = match store.texts.get(&id) {
            Some(Text::Read { leaves }) => Some(leaves.clone()),
            Some(Text::Parsing { read, .. }) => read.clone(),
            _ => None,
        };
        store.texts.insert(id, Text::Parsing { source, was, read, _task: parsing });
    }
}

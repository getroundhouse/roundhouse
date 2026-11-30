use super::super::parse::Again;
use super::super::{AT_ONCE, Of, Parsed, Taken, Text, TextKey, Texts, parse};
use gpui_kit::App;
use std::rc::Rc;

/// How a text is to be parsed on another thread: `source` whole, with `taken` elements taken by the transcript, and
/// only its first `shown` bytes drawn, if it says, or again from where `again` says, as it goes on from `was`, which is
/// what it was parsed as before, if it was, and what it's drawn as until it's in.
pub(in super::super) struct Apart {
    pub(super) source: String,
    pub(super) taken: Taken,
    pub(super) shown: Option<usize>,
    pub(super) was: Option<Rc<Parsed>>,
    pub(super) again: Option<Again>,
}

impl Texts {
    /// What the text known as `id` is drawn as now that it says `source`, if it has a parse to draw, and how it's to be
    /// parsed on another thread, if it is. A text is parsed where it's drawn when what's to be parsed of it is short:
    /// all of it, or for one that goes on from what it was parsed as, what's parsed again from near its end. A longer
    /// one is parsed on another thread, and is drawn as it was meanwhile, if it was parsed before, so it doesn't go
    /// blank between, as a reply would if its record said other than what was written of it. While a parse is on
    /// another thread, another isn't started for a text that goes on from what that's parsing, so a text that goes on
    /// faster than a parse ends, such as one the agent is writing, is drawn as each parse comes in.
    ///
    /// Only a text drawn where it can go on, at the end of the chat, as [`Of::can_go_on`] says, is parsed again from
    /// near its end, since what that makes of it can differ from a whole parse, as [`parse::again`] says. Drawn
    /// anywhere else, one joined from such parses is parsed whole, once, as a reply is the first time it's drawn in
    /// the row of its record, so it's drawn there as it will be whenever it's parsed afresh, such as when its chat is
    /// next opened. So is one that says more there than it was parsed as, and one whose taken elements differ, as a
    /// reply's images are in the row of its record, and not while it's written. Only the first `shown` bytes of one
    /// that says are drawn, as [`parse::parse_shown`] says.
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

    /// Parses the text known as `id` on another thread, as `apart` says, unless what it says goes on from what's being
    /// parsed of it, and measures the row it's in then again once it's in. It says what it said, so there's nothing
    /// new to find in it.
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

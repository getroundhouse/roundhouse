use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{AppContext as _, Context, Focusable as _, SharedString, Window};

use super::side::Side;
use super::{CodeView, LongLines};
use crate::colouring::Coloured;
use crate::feed::{Beside, Feed, Spacers, Tints, words};
use crate::in_place;
use crate::lines::{COLOURED_UP_TO, Lines};

/// Replacements of byte ranges of the text that shows, in order and apart.
pub(crate) type Edits = Vec<(Range<usize>, String)>;

/// How a side's lines go in, given what it shows.
enum Going {
    /// In place of nothing, or of what shows, as new.
    Whole,
    /// As these edits of what shows, none for the same text.
    Edited(Edits),
    /// As edits of this text, which shows, still to be worked out from the texts alone, as lines with no keys are.
    Compared(SharedString),
}

impl CodeView {
    /// Shows `lines` on one side. Lines shown again are changed by edits from what shows, so what's selected and where
    /// it's scrolled to stay with the text around them, and the colours stay until the new ones are worked out.
    /// What's shown beside them goes in with them.
    pub fn show(&mut self, lines: Lines, window: &mut Window, cx: &mut Context<Self>) {
        self.show_sides(vec![lines], window, cx);
    }

    /// Shows `old` on the left and `new` on the right, both in the same frame, each changed by edits from what shows,
    /// as one side's lines are. From one side, the old side's lines are what showed, edited, so the line at the top
    /// stays at the top, as it does going back to one.
    pub fn show_side_by_side(&mut self, old: Lines, new: Lines, window: &mut Window, cx: &mut Context<Self>) {
        self.show_sides(vec![old, new], window, cx);
    }

    /// Shows nothing, at once, and the next lines go in as new, at the top.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_link(cx);
        self.changing = None;
        for side in &mut self.sides {
            side.colouring = None;
            side.text = SharedString::default();
            side.editor.update(cx, |editor, cx| editor.set_value("", window, cx));
        }
        for ix in 0..self.sides.len() {
            self.set_feed(ix, Feed::default(), cx);
        }
    }

    fn show_sides(&mut self, lines: Vec<Lines>, window: &mut Window, cx: &mut Context<Self>) {
        self.changing = None;
        self.clear_link(cx);
        self.reshape(lines.len(), window, cx);
        let goings: Vec<Going> = lines.iter().zip(&self.sides).map(|(lines, side)| going(side, lines, cx)).collect();
        if !goings.iter().any(|going| matches!(going, Going::Compared(_))) {
            let edits = goings.into_iter().map(|going| match going {
                Going::Whole => None,
                Going::Edited(edits) => Some(edits),
                Going::Compared(_) => unreachable!("none is compared"),
            });
            return self.put(lines, edits.collect(), window, cx);
        }
        let texts: Vec<SharedString> = lines.iter().map(|lines| lines.text.clone()).collect();
        let compared: Vec<SharedString> = self.sides.iter().map(|side| side.text.clone()).collect();
        let changes = cx.background_spawn(async move {
            let compared = goings.into_iter().zip(texts).map(|(going, text)| match going {
                Going::Whole => None,
                Going::Edited(edits) => Some(edits),
                Going::Compared(shown) => Some(in_place::edits(&shown, &text)),
            });
            compared.collect::<Vec<_>>()
        });
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let edits = changes.await;
            let _ = this.update_in(cx, |t, window, cx| {
                // Typed into meanwhile, so they're worked out again from what was typed.
                if t.sides.iter().zip(&compared).any(|(side, compared)| side.text != *compared) {
                    return t.show_sides(lines, window, cx);
                }
                t.put(lines, edits, window, cx);
            });
        }));
    }

    /// As many sides as `count`, the first kept, so its lines are edited into the next ones shown. The keyboard stays
    /// on a side that's kept.
    fn reshape(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        if count == self.sides.len() {
            return;
        }
        if self.focused >= count {
            self.focused = 0;
            if self.sides.iter().any(|side| side.editor.focus_handle(cx).is_focused(window)) {
                window.focus(&self.sides[0].editor.focus_handle(cx), cx);
            }
        }
        self.sides.truncate(count);
        let had = self.sides[0].editor.focus_handle(cx).is_focused(window);
        while self.sides.len() < count {
            let side = Side::new(self.sides.len(), self.long_lines, window, cx);
            self.sides.push(side);
            // The new lines have the keyboard and lead, since the old side can be all filler, as an added file's is,
            // with no line on that side to keep in place.
            self.focused = self.sides.len() - 1;
        }
        if had && self.focused > 0 {
            window.focus(&self.sides[self.focused].editor.focus_handle(cx), cx);
        }
        self.sides[0].scroll_sideways_only(count > 1, cx);
        // A side just made follows the first, which shows where it was.
        self.layer.borrow_mut().reshaped(count);
        self.set_every_side_s_spacers(cx);
        if let Some(finding) = &self.finding {
            let query = finding.field.read(cx).value();
            for side in &self.sides[1..] {
                side.editor.update(cx, |editor, cx| editor.set_search_query(query.clone(), true, cx));
            }
        }
    }

    /// Puts each side's `lines` in by its edits from what shows, or in place of it with none.
    fn put(&mut self, lines: Vec<Lines>, edits: Vec<Option<Edits>>, window: &mut Window, cx: &mut Context<Self>) {
        for (ix, (lines, edits)) in lines.into_iter().zip(edits).enumerate() {
            let Lines { text, coloured, language, feed } = lines;
            let side = &mut self.sides[ix];
            let changed = text != side.text;
            // Colours given replace those that show, so the edits needn't move them first.
            let recoloured = coloured.as_ref().is_some_and(|coloured| changed || *side.coloured.borrow() != *coloured);
            if recoloured {
                *side.coloured.borrow_mut() = Coloured::default();
            }
            match &edits {
                None => {
                    let whole = text.clone();
                    side.editor.update(cx, |editor, cx| editor.set_value(whole, window, cx));
                }
                Some(edits) if !edits.is_empty() => {
                    side.editor.update(cx, |editor, cx| editor.apply_edits(edits, window, cx));
                }
                Some(_) => {}
            }
            side.text = text.clone();
            // Colours given are taken whether or not they show already, so the language is only for typing.
            let in_language = if coloured.is_some() { None } else { language.clone() };
            side.language = language;
            if changed {
                crate::finding::text_put(self, ix, edits.as_ref(), cx);
                self.type_as_written(ix, cx);
            }
            self.set_feed(ix, feed, cx);
            self.colour(ix, text, coloured.filter(|_| recoloured), in_language, cx);
        }
    }

    /// Replaces just the annotations of an editable file, keeping its text, undo history and caret.
    pub fn annotate(&mut self, feed: Feed, cx: &mut Context<Self>) {
        debug_assert_eq!(self.sides.len(), 1);
        if self.sides[0].feed.as_ref() != &feed {
            self.set_feed(0, feed, cx);
            cx.notify();
        }
    }

    /// Only what's changed beside the lines is put in again.
    fn set_feed(&mut self, ix: usize, feed: Feed, cx: &mut Context<Self>) {
        let side = &mut self.sides[ix];
        let was = side.feed.clone();
        let (tints, words_changed, between) =
            (was.tints != feed.tints, was.words != feed.words, was.between != feed.between);
        if !tints && !words_changed && !between && was.numbers == feed.numbers && was.keys == feed.keys {
            return;
        }
        let feed = Rc::new(feed);
        side.feed = feed.clone();
        if words_changed {
            side.words.set(words(&feed, cx), cx);
        }
        if tints {
            side.tints.set_provider(Rc::new(Tints(feed)), cx);
        }
        // Sides kept level are level by both their feeds, and the rows under a line are in its tint.
        if self.levels() && (between || tints) {
            self.set_every_side_s_spacers(cx);
        } else if between {
            self.set_spacers(ix, cx);
        }
        self.sides[ix].editor.update(cx, |_, cx| cx.notify());
    }

    /// Whether lines side by side are kept level by blank rows, as they are where long lines wrap, each to as many
    /// rows as its own side's width gives it.
    fn levels(&self) -> bool {
        self.long_lines == LongLines::Wrap && self.sides.len() > 1
    }

    pub(super) fn set_every_side_s_spacers(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.sides.len() {
            self.set_spacers(ix, cx);
        }
    }

    /// A side's blank rows: those its feed keeps between lines, the room for the find bar, and those that keep its
    /// lines level with the lines beside them.
    pub(crate) fn set_spacers(&mut self, ix: usize, cx: &mut Context<Self>) {
        let side = &self.sides[ix];
        let other = self.sides.iter().enumerate().find(|(other, _)| *other != ix).filter(|_| self.levels());
        let beside = other.map(|(_, other)| Beside {
            own: side.editor.downgrade(),
            other: other.editor.downgrade(),
            feed: other.feed.clone(),
        });
        let spacers =
            Rc::new(Spacers { feed: side.feed.clone(), heights: self.heights.clone(), room: self.room, beside });
        side.editor.update(cx, |editor, cx| editor.set_spacer_provider(Some(spacers), cx));
    }

    /// Colours a side's `text` with `coloured`, or, off the main thread, in `language`, keeping the colours that show
    /// until then. With neither, the colours that show stay.
    pub(super) fn colour(
        &mut self,
        ix: usize,
        text: SharedString,
        coloured: Option<Coloured>,
        language: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(coloured) = coloured {
            self.sides[ix].colouring = None;
            return self.set_coloured(ix, coloured, cx);
        }
        let Some(language) = language else { return };
        // Plain, as `Lines::new` leaves a text over it, once it's typed past it too.
        if text.len() > COLOURED_UP_TO {
            self.sides[ix].colouring = None;
            return self.set_coloured(ix, Coloured::default(), cx);
        }
        self.sides[ix].colouring = Some(cx.spawn(async move |this, cx| {
            let coloured =
                cx.background_spawn(async move { Coloured::new(look::highlight_file(&language, &text)) }).await;
            let _ = this.update(cx, |t, cx| t.set_coloured(ix, coloured, cx));
        }));
    }

    fn set_coloured(&mut self, ix: usize, coloured: Coloured, cx: &mut Context<Self>) {
        let Some(side) = self.sides.get(ix) else { return };
        *side.coloured.borrow_mut() = coloured;
        side.editor.update(cx, |_, cx| cx.notify());
    }
}

/// How `lines` go in on `side`: as edits by the keys the host gave its lines, where it gave them on both what shows
/// and what's to show, or else from the texts.
fn going(side: &Side, lines: &Lines, cx: &gpui_kit::App) -> Going {
    // Before whether nothing shows, since lines with no text, as an added file's old side, can show again.
    if lines.text == side.text {
        return Going::Edited(Edits::new());
    }
    if side.editor.read(cx).text().len() == 0 {
        return Going::Whole;
    }
    let (shown_keys, keys) = (&side.feed.keys, &lines.feed.keys);
    let by_key = (!shown_keys.is_empty() && !keys.is_empty())
        .then(|| in_place::edits_by_key(&side.text, shown_keys, &lines.text, keys));
    by_key.map_or_else(|| Going::Compared(side.text.clone()), Going::Edited)
}

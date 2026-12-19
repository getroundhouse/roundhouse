//! Drawn with the transcript's selection rather than the kit's selectable text, which belongs to the window and lets go
//! of what's selected once a row holding either end of it isn't painted. Not as the kit's code blocks either, since
//! output too long to draw whole and a file's numbered lines can't be those, so the transcript lays out all its plain
//! text one way.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::Theme;
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Window, fill,
};

use super::{Place, Text, TextAt, TextKey, Texts};
use crate::log_block::TAB;
use crate::selection::{Geometry, Pieces, Selection};

/// Positions in a selection count bytes as drawn. A copy restores each tab selected in full.
#[derive(Clone)]
pub(crate) struct PlainText {
    pub(super) shown: SharedString,
    tabs: Option<Rc<[usize]>>,
}

impl<T: Into<SharedString>> From<T> for PlainText {
    fn from(text: T) -> Self {
        Self { shown: text.into(), tabs: None }
    }
}

impl PlainText {
    pub(crate) fn expanding_tabs(text: String) -> Self {
        if !text.contains('\t') {
            return text.into();
        }
        let tabs = text.match_indices('\t').enumerate().map(|(i, (at, _))| at + i * (TAB.len() - 1)).collect();
        Self { shown: text.replace('\t', TAB).into(), tabs: Some(tabs) }
    }

    pub(crate) fn copied(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        let selected = self.shown.get(range.clone())?;
        let Some(tabs) = &self.tabs else { return Some(Cow::Borrowed(selected)) };
        let mut start = range.start;
        let mut copy = String::with_capacity(selected.len());
        for &at in tabs.iter().filter(|&&at| range.start <= at && at + TAB.len() <= range.end) {
            copy.push_str(&self.shown[start..at]);
            copy.push('\t');
            start = at + TAB.len();
        }
        copy.push_str(&self.shown[start..range.end]);
        Some(Cow::Owned(copy))
    }
}

pub(crate) struct Plain {
    pub(crate) at: Place,
    /// Stays the same while it's the same text.
    pub(crate) element: ElementId,
    pub(crate) area: ElementId,
    pub(crate) drawn: AnyElement,
    pub(crate) said: PlainText,
    pub(crate) pieces: Pieces,
}

impl Texts {
    pub(crate) fn draw_plain(&self, selection: &Selection, plain: Plain) -> AnyElement {
        let Plain { at, element, area, drawn, said, pieces } = plain;
        let known = TextKey(element);
        let mut store = self.0.borrow_mut();
        let at = store.noted(&known, at);
        let shown = said.shown.clone();
        store.texts.insert(known.clone(), Text::Plain { said });
        drop(store);
        PlainElement { known, at, area, drawn, said: shown, pieces, selection: selection.clone() }.into_any_element()
    }
}

struct PlainElement {
    known: TextKey,
    at: TextAt,
    area: ElementId,
    drawn: AnyElement,
    said: SharedString,
    pieces: Pieces,
    selection: Selection,
}

impl Element for PlainElement {
    type PrepaintState = Hitbox;
    type RequestLayoutState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.drawn.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        // Which places each piece where it's drawn, so it's where the selection is told it is.
        self.drawn.prepaint(window, cx);
        debug_assert!(self.pieces.lay_out(&self.said), "{:?} isn't laid out as it says {:?}", self.known, self.said);
        // What shows of it, which an area that scrolls it, or the list, can cut short.
        let shows = bounds.intersect(&window.content_mask().bounds);
        let geometry = [(0, Geometry::Plain(self.pieces.clone()))];
        self.selection.drawn(self.known.clone(), self.at, shows, Some(self.area.clone()), geometry);
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        let color = Theme::global(cx).tokens.colors.selection;
        for (_, range) in self.selection.selected_in(self.at, [self.said.as_ref()]) {
            for bounds in self.pieces.selected_boxes(range, &self.said) {
                window.paint_quad(fill(bounds, color));
            }
        }
        self.drawn.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::PlainText;

    #[test]
    fn a_copy_keeps_whole_tabs_and_only_the_selected_spaces_of_a_partial_tab() {
        let code = PlainText::expanding_tabs("\t    é\t\n\tend".into());

        assert_eq!(code.copied(0..4).unwrap(), "\t");
        assert_eq!(code.copied(1..3).unwrap(), "  ");
        assert_eq!(code.copied(2..12).unwrap(), "      é  ");
        assert_eq!(code.copied(4..17).unwrap(), "    é\t\n  ");
        assert_eq!(code.copied(10..22).unwrap(), "\t\n\tend");
    }
}

//! Drawn with the transcript's selection rather than the kit's selectable text, which belongs to the window and lets go
//! of what's selected once a row holding either end of it isn't painted. Not as the kit's code blocks either, since
//! output too long to draw whole and a file's numbered lines can't be those, so the transcript lays out all its plain
//! text one way.

use gpui_kit::base::Theme;
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Window, fill,
};

use super::{Place, Text, TextAt, TextKey, Texts};
use crate::selection::{Geometry, Pieces, Selection};

pub(crate) struct Plain {
    pub(crate) at: Place,
    /// Stays the same while it's the same text.
    pub(crate) element: ElementId,
    pub(crate) area: ElementId,
    pub(crate) drawn: AnyElement,
    pub(crate) said: SharedString,
    pub(crate) pieces: Pieces,
}

impl Texts {
    pub(crate) fn draw_plain(&self, selection: &Selection, plain: Plain) -> AnyElement {
        let Plain { at, element, area, drawn, said, pieces } = plain;
        let known = TextKey(element);
        let mut store = self.0.borrow_mut();
        let at = store.noted(&known, at);
        store.texts.insert(known.clone(), Text::Plain { said: said.clone() });
        drop(store);
        PlainElement { known, at, area, drawn, said, pieces, selection: selection.clone() }.into_any_element()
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
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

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

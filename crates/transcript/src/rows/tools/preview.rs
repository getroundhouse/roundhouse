//! What an edit changed, as its line shows it while the pointer rests on it, over the transcript.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{InRegion as _, Region, Typeset as _};

use super::{marks, numbered};
use crate::calls::diff;
use crate::calls::lines::Section;
use crate::find::Marks;
use crate::scroll_area::holding_wide;

const WIDTH: f32 = 560.0;
/// A dozen lines and half of the next, so a preview never covers much of the transcript, and a longer diff shows that
/// it scrolls.
const HEIGHT: f32 = 260.0;

/// An edit of the file at `path`, given its edits with [`EditPreview::edit`].
pub fn edit_preview(path: &str) -> EditPreview {
    EditPreview::of(look::language(path), Rc::default())
}

#[derive(Clone, IntoElement)]
#[must_use]
pub struct EditPreview {
    language: SharedString,
    sections: Rc<Vec<Section>>,
}

impl EditPreview {
    pub(super) fn of(language: &str, sections: Rc<Vec<Section>>) -> Self {
        EditPreview { language: language.to_string().into(), sections }
    }

    /// One of its edits, the text it replaced, `was`, and the text that became, `is`, as an edit call has them.
    pub fn edit(mut self, was: &str, is: &str) -> Self {
        Rc::make_mut(&mut self.sections).push(diff::from_text(was, is));
        self
    }

    /// With each changed line's bar `bar` wide, which in the app is [`numbered::BAR`]. It's given rather than read
    /// here, so that `on_boards` can draw an option that isn't decided at another width.
    pub(crate) fn drawn(self, bar: Pixels, window: &Window, cx: &App) -> AnyElement {
        // It isn't in the transcript, so it has nothing to find in.
        let none = Marks::default();
        let sections = marks::marked(&self.sections);
        let rows =
            (sections.iter()).flat_map(|section| numbered::rows(&self.language, section, &none, None, bar, window, cx));
        let lines = div().id("edit-preview-lines").children(rows.collect::<Vec<_>>()).test_support();
        let preview = look::raised(cx)
            .region(Region::EditPreview)
            .w(px(WIDTH))
            .max_h(px(HEIGHT))
            .py(look::Space::XSmall)
            // The wheel scrolls the diff and not the transcript under it, which would carry the line away from it.
            .occlude()
            .typeset_code(window, cx)
            // It has nothing to hand the wheel on to, so GPUI scrolls it, holding a gesture to the way it started until
            // it turns far enough. That's GPUI's `restrict_scroll_to_axis`, which the kit's `lock_scroll_axis` calls,
            // since the kit gives that only to an element that isn't also marked for tests, as a region is.
            .overflow_scroll()
            .restrict_scroll_to_axis();
        holding_wide(preview, lines).into_any_element()
    }
}

impl RenderOnce for EditPreview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(numbered::BAR, window, cx)
    }
}

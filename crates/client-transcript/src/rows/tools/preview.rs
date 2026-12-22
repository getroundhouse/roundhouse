//! What an edit changed, as its line shows it while the pointer rests on it, over the transcript.

use std::rc::Rc;

use ::transcript::calls::diff;
use ::transcript::calls::lines::Section;
use gpui_kit::base::{Align, Positioner, Scrollbar, ScrollbarMode};
use gpui_kit::{
    Anchor, App, Bounds, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, point,
    px,
};
use look::{Region, Space, Typeset as _};

use super::{marks, numbered};
use crate::find::Marks;
use crate::scroll_area::holding_wide;

const WIDTH: Pixels = px(480.0);
const LINES: f32 = 6.5;

/// An edit of the file at `path`, given its edits with [`EditPreview::edit`].
pub fn edit_preview(path: &str) -> EditPreview {
    EditPreview::of(path, Rc::default())
}

#[derive(Clone, IntoElement)]
#[must_use]
pub struct EditPreview {
    path: SharedString,
    sections: Rc<Vec<Section>>,
}

impl EditPreview {
    pub(super) fn of(path: &str, sections: Rc<Vec<Section>>) -> Self {
        EditPreview { path: path.to_string().into(), sections }
    }

    pub(in crate::rows) fn over(
        self,
        id: ElementId,
        row: impl IntoElement,
        chip: Bounds<Pixels>,
        window: &Window,
    ) -> look::HoverCard {
        let edge = Space::Large.size();
        let gap = Space::Small.size();
        let width = WIDTH.min(window.viewport_size().width - edge * 2.0);
        let lines = self.sections.iter().flatten().take(7).count() + self.sections.len().saturating_sub(1);
        let height = look::CodeLines::File.height(window)
            * f32::from(u8::try_from(lines).unwrap_or(u8::MAX)).min(LINES)
            + Space::Medium.size() * 3.0
            + look::Type::Body.default_lines(window)
            + look::EDGE * 2.0;
        let beside =
            chip.top() < edge + gap + height && chip.right() + gap + width + edge <= window.viewport_size().width;
        let position = if beside {
            Positioner::corner(Anchor::TopLeft, chip.top_right() + point(gap, Pixels::ZERO))
        } else {
            Positioner::side(chip).align(Align::Start).offset(gap)
        };
        look::hover_card_with_a_button((id, "preview"))
            .positioned_by(position.margin(edge))
            .trigger_style(gpui_kit::StyleRefinement::default().w_full().h(look::RowSize::Small.height(window)))
            .trigger(row)
            .content(move |_, _, _| div().w(width).child(self))
    }

    /// One of its edits, the text it replaced, `was`, and the text that became, `is`, as an edit call has them.
    pub fn edit(mut self, was: &str, is: &str) -> Self {
        Rc::make_mut(&mut self.sections).push(diff::from_text(was, is));
        self
    }
}

impl RenderOnce for EditPreview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window.use_keyed_state("preview-scroll", cx, |_, _| ScrollHandle::new());
        let handle = handle.read(cx);
        let sections = marks::marked(&self.sections);
        let language = look::language(&self.path);
        let line_text = look::LineText::new(window, cx);
        let name = line_text
            .code
            .set(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .text_color(look::colors(cx).text_muted),
            )
            .child(self.path.clone());
        let mut header = look::card_heading("This edit").after(name);
        if sections.len() > 1 {
            header = header.end(format!("{} changes", sections.len()));
        }
        let mut lines = div().id("edit-preview-lines").typeset_code(window, cx);
        let none = Marks::default();
        for (index, section) in sections.iter().enumerate() {
            if index > 0 {
                lines = lines.child(numbered::gap(window, cx));
            }
            lines = lines.children(numbered::rows(language, section, &none, None, window, cx));
        }
        let body = div()
            .id("preview-body")
            .max_h(look::CodeLines::File.height(window) * LINES)
            .overflow_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(handle);
        let bar = Scrollbar::vertical(handle).mode(ScrollbarMode::Always).viewport_from_layout();
        look::card(look::CardKind::Over, look::CardWidth::Fills).region(Region::EditPreview).heading(header).child(
            div()
                .relative()
                .child(holding_wide(body, lines.test_support()))
                .child(div().absolute().inset_0().child(bar)),
        )
    }
}

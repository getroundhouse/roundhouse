//! A call's line in a compact layout, which has a row for its title and what it names, and rows under it for what
//! follows, for boards to show until it's built.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, Stateful, Styled, Window, div, relative};
use look::LineText;

use super::call_line::{CallLine, Part, grouped, runs, together};
use super::frame::SIZE;

/// How a line is set out in a compact layout.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WhenCompact {
    /// As in a wider one, where what follows the title gives way.
    OneRow,
    /// A row for its title and what it names, and rows under it for what follows.
    TwoRows,
}

impl CallLine {
    /// The title and what the line names on the first row, with the lead and the button, and cut off as on one row
    /// where they don't fit. What follows is on the rows under it, each part whole unless it's wider than a row.
    pub(super) fn fill_two_rows(
        self,
        frame: Stateful<Div>,
        lead: impl IntoElement,
        title: impl IntoElement,
        line_text: &LineText,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let height = SIZE.height(window);
        let on_a_row = |element: AnyElement| {
            h_flex()
                .min_h(height)
                .flex_none()
                .max_w_full()
                .min_w_0()
                .overflow_hidden()
                .child(element)
                .into_any_element()
        };
        let named = self.parts.iter().position(Part::is_shape).map_or(0, |at| at + 1);
        let mut parts = self.parts;
        let rest: Vec<AnyElement> =
            grouped(parts.split_off(named)).into_iter().map(|run| on_a_row(on_rows(run, line_text, cx))).collect();
        let title = div().flex_none().max_w(relative(0.7)).overflow_hidden().text_ellipsis().child(title);
        let first = h_flex()
            .h(height)
            .min_w_0()
            .overflow_hidden()
            .gap(look::Space::Small)
            .child(line_text.body.set(title))
            .children(runs(parts, line_text, cx));
        let following = (!rest.is_empty())
            .then(|| div().flex().flex_row().flex_wrap().gap_x(look::Space::Small.size()).children(rest));
        let body = v_flex().flex_1().min_w_0().child(first).children(following);
        let first_row = || h_flex().h(height).flex_none();
        frame
            .h_auto()
            .items_start()
            .child(first_row().child(lead))
            .child(body)
            .when_some(self.action, |frame, action| frame.child(first_row().child(action)))
    }
}

/// Notes, which are never cut off, go on to the next row where they don't fit on one. Anything else is as on one row.
fn on_rows(run: Vec<Part>, line_text: &LineText, cx: &App) -> AnyElement {
    let notes: Option<Vec<String>> =
        run.iter().map(|part| if let Part::Note(text) = part { Some(text.to_string()) } else { None }).collect();
    match notes {
        Some(notes) => line_text
            .body
            .set(div().min_w_0().whitespace_normal().text_color(look::colors(cx).text_faint).child(notes.join(" ")))
            .into_any_element(),
        None => together(run, line_text, cx),
    }
}

impl Part {
    /// What a line names, set as a shape, rather than words about it.
    fn is_shape(&self) -> bool {
        matches!(self, Part::Pill(..) | Part::Chip(_) | Part::Badge(_))
    }
}

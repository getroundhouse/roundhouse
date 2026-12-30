//! A call's line in a compact layout, which has a row for its title and what it names, and rows under it for what
//! follows, so what follows is never cut off to make room for what it names.

use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, Stateful, Styled, Window, div};
use look::LineText;

use super::call_line::CallLine;
use super::frame::{SIZE, on_two_rows};
use super::parts::{Part, grouped, runs, together};

impl CallLine {
    /// The title and what the line names, every shape of it together, on the first row, with the lead and the button,
    /// and cut off as on one row where they don't fit. What follows is on the rows under it, each part whole unless
    /// it's wider than a row.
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
        let (parts, under, attribution) = rows_of(self.parts);
        let mut rest: Vec<AnyElement> =
            grouped(under).into_iter().map(|run| on_a_row(on_rows(run, line_text, cx))).collect();
        if let Some(attribution) = attribution {
            let row = h_flex()
                .w_full()
                .min_h(height)
                .gap(look::Space::Small)
                .children(attribution.into_iter().map(|part| part.starting_a_row().render(line_text, cx)));
            rest.push(row.into_any_element());
        }
        let title = super::call_line::title(title, !parts.is_empty(), line_text);
        let first = h_flex()
            .h(height)
            .min_w_0()
            .overflow_hidden()
            .gap(look::Space::Small)
            .child(title)
            .children(runs(parts, line_text, cx));
        let following = (!rest.is_empty()).then(|| {
            div().flex().flex_row().flex_wrap().gap_x(look::Space::Small.size()).children(rest).into_any_element()
        });
        on_two_rows(frame, lead, first, following, self.action.map(IntoElement::into_any_element), window)
    }
}

/// What goes on the first row, which is what the line names, every shape of it together, and what goes on the rows
/// under it, the first of which starts its row.
pub(super) fn rows_of(mut parts: Vec<Part>) -> (Vec<Part>, Vec<Part>, Option<Vec<Part>>) {
    // A trailing attribution belongs together below the answer. Its chip can be the line's only shape.
    let attribution =
        matches!(parts.as_slice(), [.., Part::SetApart(_), Part::Chip(_)]).then(|| parts.split_off(parts.len() - 2));
    let named = (parts.iter().position(Part::beside_title))
        .map_or(0, |at| at + parts[at..].iter().take_while(|part| part.beside_title()).count());
    let mut under = parts.split_off(named).into_iter();
    let under = under.next().map(Part::starting_a_row).into_iter().chain(under).collect();
    (parts, under, attribution)
}

/// Notes, which are never cut off, go on to the next row where they don't fit on one. Anything else is as on one row.
fn on_rows(run: Vec<Part>, line_text: &LineText, cx: &App) -> AnyElement {
    let notes: Option<Vec<String>> = run.iter().map(Part::noted).collect();
    match notes {
        Some(notes) => line_text
            .body
            .set(div().min_w_0().whitespace_normal().text_color(look::colors(cx).text_faint).child(notes.join(" ")))
            .into_any_element(),
        None => together(run, line_text, cx),
    }
}

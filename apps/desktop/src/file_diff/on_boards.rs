//! A range on a real diff, with the same comment editor and saved actions as one line.

use std::rc::Rc;

use gpui_kit::{App, Context, IntoElement as _, ParentElement as _, Styled as _, div};
use look::Typeset as _;
use protocol::model::DiffSide;

use super::{FileDiff, draw};

impl FileDiff {
    pub fn preview_comment_range(
        &self,
        from: (DiffSide, u32),
        to: (DiffSide, u32),
        dragging: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &self.viewer else { panic!("the diff must be loaded before marking a block") };
        let drawn = self.between.borrow();
        let column = if from.0 == DiffSide::Old { 0 } else { drawn.at.len() - 1 };
        let positions = &drawn.at[column];
        let row =
            |line| positions.iter().position(|at| *at == Some(line)).unwrap_or_else(|| panic!("missing line {line:?}"));
        let (anchor, tip) = (row(from), row(to));
        let rows = anchor.min(tip)..anchor.max(tip) + 1;
        let span = |side| {
            let mut numbers = positions[rows.clone()].iter().flatten().filter_map(|&(s, n)| (s == side).then_some(n));
            numbers.next().map(|start| match numbers.next_back() {
                Some(end) => format!("{start}–{end}"),
                None => start.to_string(),
            })
        };
        let label = match (span(DiffSide::Old), span(DiffSide::New)) {
            (Some(old), Some(new)) => format!("Removed {old} · Added {new}"),
            (Some(old), None) => format!("Removed lines {old}"),
            (None, Some(new)) => format!("Lines {new}"),
            (None, None) => unreachable!("a range has at least one line"),
        };
        let view = cx.weak_entity();
        let bands = self.between.clone();
        viewer.update(cx, |lines_view, cx| {
            if dragging || self.draft.is_some() {
                lines_view.preview_comment(column, rows, dragging, cx);
            }
            if dragging {
                return;
            }
            let annotated = Rc::new(move |key, gutter, window: &mut gpui_kit::Window, cx: &mut App| {
                let band = bands.borrow().bands.get(&key).cloned();
                let range = div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typeset(look::Type::Detail, window)
                    .text_color(look::colors(cx).text_muted)
                    .child(label.clone());
                draw::between(band.as_ref(), gutter, Some(range.into_any_element()), view.clone(), window, cx)
            });
            lines_view.draw_rows_with(annotated, cx);
        });
    }
}

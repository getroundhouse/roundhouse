//! What `each` draws, laid out: its copies in a grid, a column for each value of its first list and a row for each of
//! its second, labelled along the top and down the left, and the grid again under each value of a third. Each copy is
//! at its cell's top left, and the labels are drawn as the board sets words, outside what the copies are drawn for.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Div, IntoElement as _, ParentElement as _, Styled, Window, div};
use look::{Colors, Space};

use super::canvas::{Canvas, OnCanvas as _};
use super::measured::holding;
use crate::model::{Address, Node};

/// A cell of a grid, measured by its address if it has one.
type Cell = (Option<Address>, AnyElement);

/// Each grid, `columns` copies to a row and `rows` rows to a grid, with `gap` between the copies, as `copies` are drawn
/// in `drawn`.
pub(super) fn grids(
    copies: &[Node],
    drawn: Vec<Cell>,
    (columns, rows): (u16, u16),
    gap: Option<Space>,
    colors: &Colors,
    window: &Window,
) -> Vec<Cell> {
    let (columns, rows) = (usize::from(columns).max(1), usize::from(rows).max(1));
    let mut drawn = drawn.into_iter();
    copies
        .chunks(columns * rows)
        .map(|grid| {
            let lists = names(&grid[0]).len();
            // A row's label is a column before the copies.
            let labelled = lists > 1;
            let label =
                |at: &Node, list: usize| self::label(names(at).get(list).map_or("", String::as_str), colors, window);
            let mut cells: Vec<Cell> = Vec::new();
            if labelled {
                cells.push((None, div().into_any_element()));
            }
            // Apart from the column before, and from the row above.
            let after = |drawn: Div, column: usize| drawn.when(column > 0, |drawn| drawn.when_some(gap, Styled::pl));
            let below = |drawn: Div, row: usize| drawn.when(row > 0, |drawn| drawn.when_some(gap, Styled::pt));
            for (column, copy) in grid.iter().take(columns).enumerate() {
                cells.push((None, after(label(copy, 0).pb(Space::Small), column).into_any_element()));
            }
            for (row, copies) in grid.chunks(columns).enumerate() {
                if labelled {
                    cells.push((None, below(label(&copies[0], 1).pr(Space::Large), row).into_any_element()));
                }
                for column in 0..copies.len() {
                    let Some(copy) = drawn.next() else { break };
                    let cell = below(after(div().flex().flex_col().items_start(), column), row);
                    cells.push((None, holding(cell, vec![copy]).into_any_element()));
                }
            }
            let across = u16::try_from(columns + usize::from(labelled)).unwrap_or(u16::MAX);
            let laid = holding(div().grid().grid_cols_max_content(across).items_start(), cells);
            let drawn = match names(&grid[0]).get(2) {
                Some(name) => div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(said(name).canvas(Canvas::Headline, window).text_color(colors.text).mb(Space::Small))
                    .child(laid),
                None => laid,
            };
            (None, drawn.into_any_element())
        })
        .collect()
}

/// The names of a copy's values, the column's first.
fn names(copy: &Node) -> &[String] {
    match copy {
        Node::For(each) => &each.names,
        Node::Says(_)
        | Node::Group(_)
        | Node::Screen(_)
        | Node::Box(_)
        | Node::Text(_)
        | Node::Icon(_)
        | Node::Shape(_)
        | Node::Mark(_)
        | Node::Words(_)
        | Node::Component(_)
        | Node::Note(_) => &[],
    }
}

/// A column's or a row's label, by the name of its value.
pub(super) fn label(name: &str, colors: &Colors, window: &Window) -> Div {
    said(name).canvas(Canvas::Label, window).text_color(colors.text_muted)
}

/// A value's name as words, such as `Not planned` for `not-planned`.
fn said(name: &str) -> Div {
    let mut words = name.replace('-', " ");
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    div().child(words)
}

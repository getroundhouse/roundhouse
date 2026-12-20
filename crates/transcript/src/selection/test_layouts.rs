use gpui_kit::{
    IntoElement as _, ParentElement as _, Styled as _, StyledText, TextLayout, VisualTestContext, div, point, px, size,
};

use super::Pieces;

pub(super) fn laid_out(window: &mut VisualTestContext, texts: &[&'static str], gap: f32) -> Vec<TextLayout> {
    let shown: Vec<StyledText> = texts.iter().map(|text| StyledText::new(*text)).collect();
    let layouts = shown.iter().map(|text| text.layout().clone()).collect();
    let column = div().w(px(200.0)).flex().flex_col().gap(px(gap)).children(shown);
    window.draw(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)), |_, _| column.into_element());
    layouts
}

pub(super) fn in_pieces(window: &mut VisualTestContext, texts: &[&'static str], gap: f32) -> (Pieces, Vec<TextLayout>) {
    let layouts = laid_out(window, texts, gap);
    let mut each = layouts.iter().cloned();
    let pieces = Pieces::lines(texts.iter().copied(), |_, _| each.next().expect("a layout for each piece"));
    (pieces, layouts)
}

/// The first of each row 60 wide and the second 140, as a table's cells are.
pub(super) fn side_by_side(
    window: &mut VisualTestContext,
    cells: &[[&'static str; 2]],
) -> Vec<[(&'static str, TextLayout); 2]> {
    let shown: Vec<[StyledText; 2]> = cells.iter().map(|row| row.map(StyledText::new)).collect();
    let layouts = (cells.iter().zip(&shown))
        .map(|(row, texts)| [0, 1].map(|cell| (row[cell], texts[cell].layout().clone())))
        .collect();
    let rows = shown.into_iter().map(|[name, said]| {
        div().flex().flex_row().child(div().w(px(60.0)).child(name)).child(div().w(px(140.0)).child(said))
    });
    let table = div().w(px(200.0)).flex().flex_col().children(rows);
    window.draw(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)), |_, _| table.into_element());
    layouts
}

pub(super) fn one_above_another(
    window: &mut VisualTestContext,
    first: &[&'static str],
    second: &[&'static str],
    second_top: f32,
) -> (Vec<TextLayout>, Vec<TextLayout>) {
    let shown = |texts: &[&'static str]| texts.iter().map(|text| StyledText::new(*text)).collect::<Vec<_>>();
    let (first, second) = (shown(first), shown(second));
    let layouts = |texts: &[StyledText]| texts.iter().map(|text| text.layout().clone()).collect();
    let laid_out = (layouts(&first), layouts(&second));
    let column =
        |top: f32, gap: f32| div().absolute().top(px(top)).left(px(0.0)).w(px(200.0)).flex().flex_col().gap(px(gap));
    let both = div()
        .relative()
        .size_full()
        .child(column(0.0, 4.0).children(first))
        .child(column(second_top, 12.0).children(second));
    window.draw(point(px(0.0), px(0.0)), size(px(200.0), px(2000.0)), |_, _| both.into_element());
    laid_out
}

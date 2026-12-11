use gpui_kit::{App, Div, FontWeight, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{INLINE_CODE, LIST_ITEM_GAP, MARKDOWN_HEADINGS, PARAGRAPH_GAP, STRONG, Type, Typeset as _};

use super::table::Columns;

const COLUMNS: Columns = Columns { name: 180.0, sample: 320.0, written: 160.0, row: 0.0 };

/// Each of Markdown's headings, inline code and the room between a list's items, as a share of the text it's in, and
/// the room between paragraphs in rems, each with its size at the reach it's drawn at.
pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let body = Type::Body.size(window);
    let points = |share: f32| format!("{share:.3}× · {:.1}px", body / px(1.0) * share);
    let tall = |share: f32| (body / px(1.0) * share * 1.6).max(32.0);
    let set = |share: f32, weight: FontWeight| {
        div().w(px(COLUMNS.sample)).flex_none().typeset(Type::Body, window).text_size(body * share).font_weight(weight)
    };
    let headings = MARKDOWN_HEADINGS.iter().enumerate().map(|(level, &share)| {
        let sample = set(share, STRONG).child("Run the tests");
        COLUMNS.row_as_tall_as(tall(share), format!("Heading {}", level + 1), sample, points(share), window, cx)
    });
    let code = {
        let sample = div().w(px(COLUMNS.sample)).flex_none().typeset_code(window, cx).text_size(body * INLINE_CODE);
        COLUMNS.row_as_tall_as(tall(1.0), "Inline code", sample.child("cargo test"), points(INLINE_CODE), window, cx)
    };
    let gap = |tall: Pixels| {
        let block = div().h(tall).w(px(48.0)).bg(look::colors(cx).raised);
        div().w(px(COLUMNS.sample)).flex_none().child(block)
    };
    let paragraphs = PARAGRAPH_GAP.to_pixels(window.rem_size());
    let between_paragraphs = format!("{} rem · {:.1}px", PARAGRAPH_GAP.0, paragraphs / px(1.0));
    let gaps = [
        COLUMNS.row_as_tall_as(tall(1.0), "Between paragraphs", gap(paragraphs), between_paragraphs, window, cx),
        COLUMNS.row_as_tall_as(
            tall(1.0),
            "Between a list's items",
            gap(body * LIST_ITEM_GAP),
            points(LIST_ITEM_GAP),
            window,
            cx,
        ),
    ];
    COLUMNS.of(headings.chain([code]).chain(gaps), cx)
}

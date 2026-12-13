//! The group owns the space around its rows. Each row keeps its normal mark, words and action.
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, Div, ParentElement as _, Styled as _, Window, div};
use look::{RowSize, Size, Space};

pub(super) fn branches(rows: Vec<AnyElement>, window: &Window) -> Div {
    let mark = Size::Inline.width(window);
    let indent = mark + Space::Small.size();
    // On a phone the note goes below the chip. The branch still meets the first row's mark.
    let middle = RowSize::Small.height(window) / 2.0;
    let count = rows.len();
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        let stem = div()
            .absolute()
            .left(mark / 2.0)
            .top(-Space::XSmall.size())
            .map(|stem| if index + 1 == count { stem.h(middle + Space::XSmall.size()) } else { stem.bottom_0() })
            .child(look::line().down());
        let arm =
            div().absolute().left(mark / 2.0).top(middle).w(mark / 2.0 + Space::XSmall.size()).child(look::line());
        div().relative().pl(indent).child(stem).child(arm).child(row)
    });
    v_flex().gap(Space::XSmall).children(rows)
}

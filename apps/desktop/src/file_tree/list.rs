use std::ops::Range;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, TestSupportExt as _,
    UniformListScrollHandle, Window, div, uniform_list,
};

/// Keep row contents clear of the expanded scrollbar even while it's hidden, so nothing moves on hover.
pub(crate) const SCROLLBAR_ROOM: look::Space = look::Space::XSmall;

pub(crate) fn file_list(
    id: &'static str,
    count: usize,
    scroll: &UniformListScrollHandle,
    draw: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> AnyElement {
    let rows = uniform_list("rows", count, draw)
        .track_scroll(scroll)
        .size_full()
        .p(look::ROWS_INSET)
        .pr(look::ROWS_INSET.size() + SCROLLBAR_ROOM.size());
    div()
        .id(id)
        .relative()
        .flex_1()
        .w_full()
        .overflow_hidden()
        .child(rows)
        .vertical_scrollbar(scroll)
        .test_support()
        .into_any_element()
}

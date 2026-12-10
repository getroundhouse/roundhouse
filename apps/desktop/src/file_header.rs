use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Styled, Window, div};
use look::{Region, Shaped as _};

use crate::file_tree::split;

/// `note` goes after the pill, such as the path it was renamed from, and each of `end` at the bar's end, in order.
pub(crate) fn file_header(
    path: &str,
    note: Option<String>,
    end: impl IntoIterator<Item = AnyElement>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let (folders, name) = split(path);
    let (folders, name) = (folders.to_string(), name.to_string());
    // The folders give way before the name does, as they do in the sidebar. As tall as a regular button, as the switch
    // of views beside it in a diff is.
    let pill = h_flex()
        .flex_shrink(1.0)
        .min_w_0()
        .h(look::ControlSize::Regular.height(window))
        .px(look::Space::Small)
        .corners(look::Corner::Control)
        .bg(colors.raised)
        .whitespace_nowrap()
        .when(!folders.is_empty(), |pill| {
            pill.child(
                div().flex_shrink(1.0).min_w_0().overflow_hidden().text_ellipsis().text_color(muted).child(folders),
            )
        })
        .child(div().flex_shrink_0().child(name));
    let bar = bar().child(pill).child(copy_path(path, window, cx)).children(note.map(|note| {
        div()
            .flex_shrink(1.0)
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_color(muted)
            .child(note)
    }));
    end.into_iter().fold(bar, look::Bar::end).into_any_element()
}

const GROUP: &str = "file-bar";

pub(crate) fn bar() -> look::Bar {
    look::bar(look::BarKind::Words, look::BarSize::Regular).group(GROUP).region(Region::FileBar)
}

/// Hidden rather than left out, so what's after it doesn't move when it shows.
pub(crate) fn copy_path(path: &str, window: &Window, cx: &App) -> AnyElement {
    let copy = look::copy_button("copy-file-path", path.to_string(), "Copy path", window, cx);
    div().flex_none().invisible().group_hover(GROUP, Styled::visible).child(copy).into_any_element()
}

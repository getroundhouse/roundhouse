use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Styled, div};
use look::{Region, Shaped as _};

use crate::file_tree::split;

/// `note` goes after the pill, such as the path it was renamed from.
pub(crate) fn file_header(path: &str, note: Option<String>, end: Option<AnyElement>, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let (folders, name) = split(path);
    let (folders, name) = (folders.to_string(), name.to_string());
    // The folders give way before the name does, as they do in the sidebar. As tall as a regular button, as the switch
    // of views beside it in a diff is.
    let pill = h_flex()
        .flex_shrink(1.)
        .min_w_0()
        .h(look::ControlSize::Regular.height())
        .px(look::Space::Small)
        .corners(look::Corner::Control)
        .bg(colors.raised)
        .whitespace_nowrap()
        .when(!folders.is_empty(), |pill| {
            pill.child(
                div().flex_shrink(1.).min_w_0().overflow_hidden().text_ellipsis().text_color(muted).child(folders),
            )
        })
        .child(div().flex_shrink_0().child(name));
    bar()
        .child(pill)
        .child(copy_path(path, cx))
        .children(note.map(|note| {
            div()
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(muted)
                .child(note)
        }))
        .when_some(end, look::Bar::end)
        .into_any_element()
}

/// What the file bar says after a renamed file's path, which is where it was renamed from.
pub(crate) fn renamed_from(old: Option<&str>, path: &str) -> Option<String> {
    old.filter(|old| *old != path).map(|old| format!("from {old}"))
}

const GROUP: &str = "file-bar";

pub(crate) fn bar() -> look::Bar {
    look::bar(look::BarKind::Words, look::BarSize::Regular).group(GROUP).region(Region::FileBar)
}

/// Hidden rather than left out, so what's after it doesn't move when it shows.
pub(crate) fn copy_path(path: &str, cx: &App) -> AnyElement {
    let copy = look::copy_button("copy-file-path", path.to_string(), "Copy path", cx);
    div().flex_none().invisible().group_hover(GROUP, Styled::visible).child(copy).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::renamed_from;

    #[spec_link::spec(
        "diff/file-tab.md",
        "the-file-bar-along-the-top-of-the-file-tab-names-the-file-with-its-folders-before-its-name-and-says-what-a-renamed-file-was-called"
    )]
    #[test]
    fn a_renamed_file_s_bar_says_where_it_was_renamed_from() {
        assert_eq!(renamed_from(Some("old.txt"), "docs/new.txt").as_deref(), Some("from old.txt"));
        assert_eq!(renamed_from(Some("a.txt"), "a.txt"), None, "a file that kept its path");
        assert_eq!(renamed_from(None, "a.txt"), None);
    }
}

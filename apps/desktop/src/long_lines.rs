//! A long line of a file or a diff wraps or runs on as the person chose, the same in every file and diff, as
//! `crate::preferences` keeps it.

use client_core::this_device::LongLines;
use code_view::CodeView;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Anchor, AnyElement, App, AppContext as _, Entity, IntoElement as _, Styled as _, Window, div};

use crate::preferences;

/// A viewer of lines whose long lines do what the person last chose, and what they choose from then on.
pub(crate) fn viewer(window: &mut Window, cx: &mut App) -> Entity<CodeView> {
    cx.new(|cx| {
        let mut viewer = CodeView::new(window, cx);
        viewer.set_long_lines(chosen(cx), window, cx);
        let follow = |viewer: &mut CodeView, window: &mut Window, cx: &mut gpui_kit::Context<CodeView>| {
            viewer.set_long_lines(chosen(cx), window, cx);
        };
        preferences::observe_in(window, cx, follow).detach();
        viewer
    })
}

fn chosen(cx: &App) -> code_view::LongLines {
    match preferences::long_lines(cx) {
        LongLines::Wrap => code_view::LongLines::Wrap,
        LongLines::RunOn => code_view::LongLines::RunOn,
    }
}

/// The button at the end of a file's bar and a diff's, whose menu has the row that wraps long lines, ticked while they
/// wrap. Until lines show there's nothing to wrap, so only its room is kept, and the controls before it stay put.
pub(crate) fn menu(lines_show: bool, window: &Window) -> AnyElement {
    let size = look::ControlSize::Regular;
    if !lines_show {
        return div().flex_none().w(size.height(window)).into_any_element();
    }
    look::icon_button("view-options", look::ButtonKind::Borderless, size, Lucide::Ellipsis)
        .tooltip("View options")
        .menu(Anchor::TopRight, |menu: look::Menu, _: &mut Window, cx| {
            let wraps = preferences::long_lines(cx) == LongLines::Wrap;
            menu.row(look::menu_row("Wrap lines").chosen(wraps).on_choose(move |_, cx| {
                preferences::set_long_lines(if wraps { LongLines::RunOn } else { LongLines::Wrap }, cx);
            }))
        })
        .into_any_element()
}

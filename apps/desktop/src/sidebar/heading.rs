use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _,
    Window, div,
};
use look::Typeset as _;

use super::{HEADING_SIZE, ROW_PAD, SORTS};
use crate::app::AppView;

const GROUP: &str = "workspaces-heading";

/// The Add project button is in words, so it isn't taken for a repository's button for a new workspace under it.
pub(super) fn heading(app: &AppView, connected: bool, window: &Window, cx: &mut Context<AppView>) -> AnyElement {
    let faint = look::Strength::XXStrong.of(look::colors(cx).text_muted);
    h_flex()
        .id(GROUP)
        .group(GROUP)
        .w_full()
        .h(HEADING_SIZE.height(window))
        .px(ROW_PAD)
        .child(div().flex_1().typeset(look::Type::Detail, window).emphasis().text_color(faint).child("Workspaces"))
        .child(sort_button(app, cx))
        .child(
            look::button("add-project", look::ButtonKind::Faint, look::ControlSize::Small, "Add project")
                .icon(IconName::Plus)
                .off(!connected)
                .on_click(cx.listener(|t, _, window, cx| t.add_repository(window, cx))),
        )
        .test_support()
        .into_any_element()
}

/// Shows only while the pointer is on the heading or its menu is open, so the list stays quiet, as a row's archive
/// button does.
fn sort_button(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let current = crate::settings::get(cx).sidebar_sort;
    let opens = cx.weak_entity();
    look::icon_button("sort-workspaces", look::ButtonKind::Faint, look::ControlSize::Small, Lucide::ArrowUpDown)
        .tooltip("Sort workspaces")
        .when(!app.sidebar.sort_menu_open, |button| button.shown_while_over(GROUP))
        .menu(Anchor::TopRight, move |menu: look::Menu, _: &mut Window, _| {
            SORTS.into_iter().fold(menu.label("Sort by"), |menu, sort| {
                let row = look::menu_row(sort.label()).chosen(sort == current).on_choose(move |_, cx| {
                    crate::settings::change(cx, |settings| settings.sidebar_sort = sort);
                });
                menu.row(row)
            })
        })
        .on_open_change(move |open, _, cx| {
            let _ = opens.update(cx, |t, cx| {
                t.sidebar.sort_menu_open = *open;
                cx.notify();
            });
        })
}

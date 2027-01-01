//! What a right-click offers on a link, whether it's a chip or words.

use gpui_kit::assets::IconName;
use gpui_kit::{App, ClipboardItem, Window};
use look::{Menu, Reach, menu_row};
use protocol::link::Link;

pub fn web_link_rows(menu: Menu, url: &str) -> Menu {
    let open = url.to_owned();
    menu.row(menu_row("Open link").icon(IconName::ArrowUpRight).on_choose(move |_, cx| cx.open_url(&open)))
        .row(copying(url.to_owned()))
}

/// For a workspace, a chat, a proposal or a project. None on a handheld, whose workspace menus leave its link out too.
pub fn roundhouse_link_rows(menu: Menu, link: &Link, open: impl Fn(&mut App) + 'static, window: &Window) -> Menu {
    if Reach::of(window) == Reach::Handheld {
        return menu;
    }
    menu.row(menu_row("Open").icon(IconName::ArrowRight).on_choose(move |_, cx| open(cx))).row(copy_link(link))
}

/// For a Roundhouse link, which pastes as its chip in a prompt.
pub(crate) fn copy_link(link: &Link) -> look::MenuRow {
    copying(link.to_string())
}

fn copying(link: String) -> look::MenuRow {
    let row = menu_row("Copy link").icon(IconName::Link).copies();
    row.on_choose(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.clone())))
}

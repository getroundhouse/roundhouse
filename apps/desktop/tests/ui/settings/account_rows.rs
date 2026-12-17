#![cfg(test)]

use gpui_kit::{Bounds, Pixels, SharedString, TestAppContext};

use super::git::more;
use super::made_up::{DAY_MS, added, holding_logins, in_agents_of, with_ada};
use crate::support::{MENU, Ui};

/// Returns where the menu is, and where `row` is.
fn menu_and_row(ui: &mut Ui<'_>, button: SharedString, row: SharedString) -> (Bounds<Pixels>, Bounds<Pixels>) {
    ui.click(button);
    ui.wait("the menu", |ui| ui.has(MENU));
    (ui.bounds(MENU), ui.bounds(row))
}

fn inside(menu: Bounds<Pixels>, row: Bounds<Pixels>) -> bool {
    row.left() <= menu.left() && menu.right() <= row.right()
}

#[gpui_kit::test]
fn the_github_accounts_menu_opens_inside_the_pages_column(cx: &mut TestAppContext) {
    let work = added("claude-login-0001", "Work", 200 * DAY_MS);
    let hub = holding_logins(vec![work.clone()]);
    let ada = with_ada(&hub);
    let (_hub, mut ui) = in_agents_of(cx, hub);

    ui.click("settings-page-git");
    ui.wait("the GitHub account's row", |ui| ui.has(more(&ada.id)));
    let (menu, row) = menu_and_row(&mut ui, more(&ada.id), format!("git-account-{}", ada.id).into());

    assert!(inside(menu, row), "a GitHub account's menu, {menu:?}, reaches past the row, {row:?}");
}

//! Opening the menus, and what an item does to the window, ask nothing of a hub, so each window opens on a fake hub,
//! but for the one whose item has the hub make a chat.

use client_core::fake_hub::World;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, point, px};

use super::{in_a_workspace, on, with_a_repository};
use crate::sidebars::show_an_error;
use crate::support::{FakeHub, MENU, Stack, Ui, open_menu_item};

fn with_a_repository_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    world.repo("signals");
    let (hub, mut ui) = on(cx, world);
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    (hub, ui)
}

fn open(ui: &mut Ui<'_>) -> bool {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| !window.find_all(MENU).is_empty()).unwrap()
}

fn choose(ui: &mut Ui<'_>, menu: &str, item: &str) {
    ui.click("menus");
    ui.click_menu_item(menu);
    ui.click_menu_item(item);
}

/// The button opens the menus and an item does what its key does, on a real hub, since New Chat has the hub make a
/// chat, which the fake hub refuses.
#[gpui_kit::test]
fn the_button_opens_the_menus_and_an_item_does_what_its_key_does(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = with_a_repository(cx, &stack);
    ui.new_workspace();
    let before = ui.open_chats().len();

    ui.click("menus");
    assert!(open(&mut ui));
    ui.click_menu_item("File");
    ui.click_menu_item("New Chat");

    // The hub tells the feed of a new chat before it answers, so the chat can be open before then.
    ui.wait("the new chat to show", |ui| {
        ui.open_chats().len() == before + 1 && ui.open_chats().last() == Some(&ui.active_chat())
    });
    assert!(!open(&mut ui), "choosing an item closes the menus");
    ui.press("secondary-t");
    ui.wait("another, from the key", |ui| ui.open_chats().len() == before + 2);
}

#[gpui_kit::test]
fn the_edit_menu_edits_the_composer_and_leaves_it_focused(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    ui.input("say:hello");
    ui.press("secondary-a");

    choose(&mut ui, "Edit", "Cut");

    assert_eq!(ui.composer_text(), "");
    ui.input("typed");
    assert_eq!(ui.composer_text(), "typed", "the composer has the keys again");
}

#[gpui_kit::test]
fn an_item_that_cant_act_is_greyed_out(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_repository_on_a_fake_hub(cx);
    ui.click("menus");
    ui.click_menu_item("File");

    let new_chat = ui.cx.update_window(ui.handle, |_, window, _| open_menu_item(window, "New Chat")).unwrap();
    assert_eq!(new_chat.disabled(), Some(true), "with no workspace to open a chat in, it's off");
    ui.click_at(new_chat.bounds().center());

    assert!(open(&mut ui), "choosing it does nothing");
    assert!(ui.pane().is_none());
}

#[gpui_kit::test]
fn f10_opens_the_menus_and_escape_or_f10_closes_them(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    ui.input("half");

    ui.press("f10");
    assert!(open(&mut ui));
    ui.press("escape");
    assert!(!open(&mut ui));
    ui.press("f10");
    ui.press("f10");

    assert!(!open(&mut ui));
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed", "focus is back where it was");
}

#[gpui_kit::test]
fn pressing_the_button_again_closes_the_menus(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_repository_on_a_fake_hub(cx);
    ui.click("menus");

    ui.click("menus");

    assert!(!open(&mut ui));
}

#[spec_link::spec(
    "sidebar/hiding-and-widening.md",
    "the-button-at-the-window-s-top-left-hides-the-sidebar-and-shows-it-again"
)]
#[gpui_kit::test]
fn the_button_stays_where_it_is(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    let button = ui.bounds("menus");
    assert!(button.right() < ui.bounds("toggle-sidebar").left(), "it's first in the corner: {button:?}");

    ui.click("toggle-sidebar");
    assert_eq!(ui.bounds("menus"), button, "with the sidebar hidden");
    ui.press("secondary-,");

    ui.wait("Settings", |ui| ui.has("settings-back"));
    assert_eq!(ui.bounds("menus"), button, "over Settings");
}

fn tab_to_the_button(ui: &mut Ui<'_>) {
    for _ in 0..20 {
        ui.press("tab");
        ui.frame();
        let focused = ui.cx.update_window(ui.handle, |_, window, _| window.find("menus").focused()).unwrap();
        if focused == Some(true) {
            return;
        }
    }
    panic!("Tab never reaches the button");
}

#[gpui_kit::test]
fn the_button_opens_the_menus_from_the_keyboard(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_repository_on_a_fake_hub(cx);
    tab_to_the_button(&mut ui);

    ui.press("enter");

    assert!(open(&mut ui));
}

/// No view takes it.
#[gpui_kit::test]
fn about_can_be_chosen_from_the_menus(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_repository_on_a_fake_hub(cx);

    choose(&mut ui, "Help", "About Roundhouse");

    ui.wait("the alert", |ui| ui.asked().is_some());
}

/// While the sidebar is hidden the button is over the strip, and over an error in it.
#[gpui_kit::test]
fn the_button_leaves_an_error_under_it_alone(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    ui.click("toggle-sidebar");
    show_an_error(&mut ui);

    ui.click("menus");

    assert!(open(&mut ui));
    assert!(ui.view().error.is_some(), "the error is still there");
}

#[gpui_kit::test]
fn a_click_anywhere_else_closes_the_menus(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_repository_on_a_fake_hub(cx);
    ui.click("menus");
    let button = ui.bounds("menus");

    ui.click_at(button.center() + point(px(600.), px(300.)));

    assert!(!open(&mut ui));
}

//! These can't run on Windows, so they stand in for it: a press, then a move that says no button is held, and the
//! system saying whether one is. A row in the sidebar is held pressed until it's let go, so it's what a lost release
//! lets down.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::lost_release::{self, Button};
use gpui_kit::{ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, TestAppContext};
use gpui_kit::{point, px};
use protocol::model::WorkspaceId;

use crate::support::{FakeHub, Ui, open_on_the_world, sidebar_row, with_a_chat};

/// Gives the first workspace, which isn't showing.
fn in_a_workspace(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let [other, showing] = ["ledger", "points"].map(|name| with_a_chat(&mut world, &repo, name));
    let (fake, mut ui) = open_on_the_world(cx, world);
    ui.click(sidebar_row(&showing));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&showing) && ui.transcript().is_some());
    (fake, ui, other)
}

/// A row held pressed keeps its archive button, though the pointer has left it, until the press is let go.
#[gpui_kit::test]
fn a_rows_press_whose_release_was_lost_is_let_go_at_the_next_move(cx: &mut TestAppContext) {
    let (_fake, mut ui, pressed) = in_a_workspace(cx);
    let button = ElementId::Name(SharedString::from(format!("archive-{pressed}")));
    ui.hover(sidebar_row(&pressed));
    assert!(ui.has(button.clone()), "the pointer is over the row");
    let on_row = ui.bounds(sidebar_row(&pressed)).center();
    let elsewhere = ui.bounds("workspace-title").center();
    ui.cx.update(|cx| lost_release::the_left_button_is(Button::Up, cx));
    ui.send(MouseDownEvent { button: MouseButton::Left, position: on_row, click_count: 1, ..Default::default() });

    ui.send(MouseMoveEvent { position: elsewhere, pressed_button: None, ..Default::default() });

    assert!(!ui.has(button), "let go off the row, the pointer has left it");
}

/// On Windows, once the strip is taken for a title bar, a press on a button in it goes on with moves that say no button
/// is held.
#[gpui_kit::test]
fn a_press_held_while_moves_say_no_button_is_held_is_let_go_only_when_it_is_released(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = in_a_workspace(cx);
    assert!(ui.changes_open(), "the sidebar of changes starts open");
    let on = ui.bounds("toggle-diff").center();
    let beside = on + point(px(1.), px(0.));
    ui.cx.update(|cx| lost_release::the_left_button_is(Button::Down, cx));
    ui.send(MouseMoveEvent { position: on, pressed_button: None, ..Default::default() });
    ui.send(MouseDownEvent { button: MouseButton::Left, position: on, click_count: 1, ..Default::default() });

    ui.send(MouseMoveEvent { position: beside, pressed_button: None, ..Default::default() });

    assert!(ui.changes_open(), "the button is still held, so it isn't clicked yet");

    ui.send(MouseUpEvent { button: MouseButton::Left, position: beside, click_count: 1, ..Default::default() });

    assert!(!ui.changes_open(), "it's clicked once it's let go");
}

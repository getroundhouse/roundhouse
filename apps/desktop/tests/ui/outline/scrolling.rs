#![cfg(test)]

use gpui_kit::{ScrollDelta, TestAppContext, point, px};

use super::worlds::{Turns, open_on_a_chat};
use super::{loaded_prompt_rows, open_the_list, row_id, scrolled_to, scrolled_to_exactly, selected, wait_out_the_list};

#[gpui_kit::test]
fn the_wheel_over_the_list_scrolls_the_list_and_not_the_chat(cx: &mut TestAppContext) {
    // More than the list has room for, and long enough that the chat can move.
    let turns = (0..16).fold(Turns::default(), |turns, turn| turns.prose(2, turn));
    let (_fake, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    let first = row_id("outline-prompt", rows[0]);
    let last = row_id("outline-prompt", rows[15]);
    ui.wait("the end of the chat", |ui| scrolled_to(ui) > 0);
    open_the_list(&mut ui);
    let chat = scrolled_to(&ui);
    assert!(!ui.visible(first.clone()), "the list opens at its end");

    let wheel = |by| ScrollDelta::Pixels(point(px(0.0), px(by)));
    ui.scroll("outline-list", wheel(100_000.0));

    let pane = ui.bounds("outline-list");
    let margin = look::Space::Large.size();
    let top = ui.bounds(first.clone()).top();
    assert_eq!(top, pane.top() + margin);
    assert!(!ui.has("outline-end"));
    ui.scroll("outline-list", wheel(300.0));
    assert_eq!(ui.bounds(first.clone()).top(), top);
    ui.scroll("outline-list", wheel(-7.0));
    assert_eq!(ui.bounds(first).top(), top - px(7.0), "reversing moves the list immediately");

    ui.scroll("outline-list", wheel(-100_000.0));
    let bottom = ui.bounds(last.clone()).bottom();
    assert_eq!(bottom, pane.bottom() - margin);
    assert!(ui.has("outline-end"));
    ui.scroll("outline-list", wheel(-300.0));
    assert_eq!(ui.bounds(last.clone()).bottom(), bottom);
    ui.scroll("outline-list", wheel(7.0));
    assert_eq!(ui.bounds(last).bottom(), bottom + px(7.0));
    ui.scroll("outline-list", wheel(10.0));
    assert!(!ui.has("outline-end"), "the last prompt is now clipped");
    ui.scroll("outline-list", wheel(-1.0));
    assert!(ui.has("outline-end"), "the whole last prompt is back in view");
    assert_eq!(scrolled_to(&ui), chat, "and the chat under it stays where it was");
}

/// Each is delivered as a live chat event while the window watches.
#[gpui_kit::test]
fn the_wheel_on_the_open_ticks_moves_the_marks_past_the_pointer(cx: &mut TestAppContext) {
    let turns = (0..30).fold(Turns::default(), |turns, i| turns.turn(&[&format!("turn {i}")]));
    let (_hub, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    let before = scrolled_to_exactly(&ui);
    open_the_list(&mut ui);
    let here = ui.bounds("outline").center();
    ui.scroll("outline", ScrollDelta::Pixels(point(px(0.0), px(108.0))));
    let earlier = row_id("outline-tick", rows[20]);
    assert!(selected(&mut ui, earlier.clone()));
    assert!(ui.bounds(earlier).contains(&here));
    assert_eq!(scrolled_to_exactly(&ui), before);
    ui.hover("new-tab");
    wait_out_the_list(&mut ui);
    assert_eq!(scrolled_to_exactly(&ui), before);
}

#[gpui_kit::test]
fn scrolling_keeps_the_highlight_under_the_pointer(cx: &mut TestAppContext) {
    let turns = (0..30).fold(Turns::default(), |turns, i| turns.turn(&[&format!("turn {i}")]));
    let (_hub, mut ui, log) = open_on_a_chat(cx, turns);
    let rows = loaded_prompt_rows(&mut ui, &log);
    open_the_list(&mut ui);
    let here = row_id("outline-prompt", rows[25]);
    let earlier = row_id("outline-prompt", rows[24]);
    ui.hover(here.clone());
    assert!(selected(&mut ui, here.clone()));
    ui.scroll(here.clone(), ScrollDelta::Pixels(point(px(0.0), px(2.0))));
    assert!(selected(&mut ui, here.clone()), "a small scroll stays on the same prompt");
    let at = ui.bounds(here.clone()).center();
    let pitch = at.y - ui.bounds(earlier.clone()).center().y;
    ui.scroll(here, ScrollDelta::Pixels(point(px(0.0), pitch)));
    assert!(ui.bounds(earlier.clone()).contains(&at));
    assert!(selected(&mut ui, earlier));
    assert!(selected(&mut ui, row_id("outline-tick", rows[24])));
}

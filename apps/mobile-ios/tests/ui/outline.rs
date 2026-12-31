#![cfg(test)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use client_transcript::{OutlineClick, OutlineFeedback};
use gpui_kit::TouchPhase::{Cancelled, Ended, Moved, Started};
use gpui_kit::{AppContext as _, Pixels, TestAppContext, point, px};
use mobile::MobileApp;
use test_hub::events::{replied, text, turn_ending_with, user_prompt};
use test_hub::{TestHub, Turn};

use crate::support::{Phone, a_workspace};

fn chat(cx: &mut TestAppContext, turns: u32) -> (TestHub, Phone<'_>) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut events = Vec::new();
    for turn in 0..turns {
        turn_ending_with(
            &mut events,
            user_prompt(&format!("Check number {turn}")),
            [text(&format!("reply-{turn}"), "Done")],
            replied("Done", 12, 0.04),
        );
    }
    hub.chat(&workspace.id, Turn::Idle, events);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the outline", |phone| phone.has("outline"));
    (hub, phone)
}

fn scrolled(phone: &Phone<'_>) -> Pixels {
    let view = phone.cx.read_entity(&phone.app, MobileApp::transcript).unwrap();
    phone.cx.read_entity(&view, |t, _| t.list().scrolled())
}

fn settle(phone: &mut Phone<'_>) {
    phone.cx.executor().advance_clock(Duration::from_millis(400));
    phone.frame();
}

#[gpui_kit::test]
fn dragging_previews_until_lift_and_pulling_past_the_ticks_goes_to_the_last_reply(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 20);
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let feedback = clicks.clone();
    phone.cx.update(|cx| cx.set_global(OutlineFeedback(Box::new(move |click| feedback.borrow_mut().push(click)))));
    let end = scrolled(&phone);
    let ticks = phone.bounds("outline");
    assert!(ticks.size.width >= px(44.0));
    let start = ticks.center();
    let earlier = start - point(px(0.0), px(48.0));
    phone.touch(Started, start);
    phone.touch(Moved, earlier);
    settle(&mut phone);
    assert!(phone.has("outline-list"));
    assert_eq!(scrolled(&phone), end);
    phone.touch(Ended, earlier);
    settle(&mut phone);
    assert!(!phone.has("outline-list"));
    let chosen = scrolled(&phone);
    assert!(chosen < end);
    let latest = phone.bounds("latest-button");
    let past = point(start.x, ticks.bottom() + px(50.0));
    phone.touch(Started, start);
    phone.touch(Moved, past);
    settle(&mut phone);
    assert_eq!(scrolled(&phone), chosen);
    assert_eq!(phone.bounds("latest-button"), latest, "the gesture uses the same button in the same place");
    assert!(clicks.borrow().contains(&OutlineClick::Tick));
    assert_eq!(clicks.borrow().last(), Some(&OutlineClick::Latest));
    phone.touch(Cancelled, past);
    settle(&mut phone);
    assert_eq!(scrolled(&phone), chosen);
    phone.touch(Started, start);
    phone.touch(Moved, past);
    phone.touch(Ended, past);
    settle(&mut phone);
    assert_eq!(scrolled(&phone), end);
    assert!(!phone.has("latest-button"));
    phone.touch(Started, start);
    phone.touch(Moved, past);
    settle(&mut phone);
    assert_eq!(phone.bounds("latest-button"), latest, "pulling shows the button even at the end");
    phone.touch(Cancelled, past);
    settle(&mut phone);
    assert!(!phone.has("latest-button"));
}

#[gpui_kit::test]
fn a_tap_opens_the_folded_chat_and_a_second_tap_can_pick_a_bubble(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 20);
    let end = scrolled(&phone);
    let start = phone.bounds("outline").center();
    phone.touch(Started, start);
    phone.touch(Ended, start);
    settle(&mut phone);
    assert!(phone.has("outline-list"));
    let bubble = phone.bounds("outline-prompt/53").center();
    assert!((bubble.y - start.y).abs() < px(1.0));
    phone.touch(Started, bubble);
    phone.touch(Ended, bubble);
    settle(&mut phone);
    assert!(!phone.has("outline-list"));
    assert!(scrolled(&phone) < end);
}

#[gpui_kit::test]
fn holding_the_edge_of_three_hundred_prompts_keeps_browsing_until_cancelled(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 300);
    let rail = phone.bounds("outline");
    let start = point(rail.center().x, rail.top() + px(4.0));
    let end = scrolled(&phone);
    phone.touch(Started, start);
    phone.frame();
    settle(&mut phone);
    for _ in 0..12 {
        phone.cx.executor().advance_clock(Duration::from_millis(40));
        phone.frame();
    }
    assert!(!phone.has("outline-tick/1197"), "the last tick has moved out of view");
    assert!(phone.has("outline-list"));
    phone.touch(Cancelled, start);
    settle(&mut phone);
    assert_eq!(scrolled(&phone), end);
    assert!(!phone.has("outline-list"));
    assert!(phone.has("outline-tick/1197"));
}

#[gpui_kit::test]
fn panning_after_a_tap_only_moves_the_outline(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 20);
    let end = scrolled(&phone);
    let start = phone.bounds("outline").center();
    phone.touch(Started, start);
    phone.touch(Ended, start);
    settle(&mut phone);
    let bubble = phone.bounds("outline-prompt/53").center();
    phone.touch(Started, bubble);
    let moved = bubble + point(px(0.0), px(100.0));
    phone.touch(Moved, moved);
    phone.frame();
    assert!(phone.bounds("outline-prompt/53").center().y > bubble.y);
    phone.touch(Ended, moved);
    settle(&mut phone);
    assert!(phone.has("outline-list"));
    assert_eq!(scrolled(&phone), end);
}

#[gpui_kit::test]
fn tapping_empty_space_leaves_the_chat_where_it_was(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 20);
    let end = scrolled(&phone);
    let start = phone.bounds("outline").center();
    phone.touch(Started, start);
    phone.touch(Ended, start);
    settle(&mut phone);
    assert!(phone.has("outline-list"));
    let empty = point(px(68.0), start.y);
    phone.touch(Started, empty);
    phone.touch(Ended, empty);
    settle(&mut phone);
    assert!(!phone.has("outline-list"));
    assert_eq!(scrolled(&phone), end);
}

#[gpui_kit::test]
fn pulling_back_after_the_stronger_tap_returns_to_the_prompt(cx: &mut TestAppContext) {
    let (_hub, mut phone) = chat(cx, 20);
    let end = scrolled(&phone);
    let ticks = phone.bounds("outline");
    let start = ticks.center();
    let past = point(start.x, ticks.bottom() + px(52.0));
    phone.touch(Started, start);
    phone.touch(Moved, past);
    settle(&mut phone);
    phone.touch(Moved, start);
    phone.touch(Ended, start);
    settle(&mut phone);
    assert!(scrolled(&phone) < end);
    assert!(!phone.has("outline-list"));
}

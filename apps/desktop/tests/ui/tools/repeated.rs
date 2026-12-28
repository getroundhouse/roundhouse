#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::model::SessionStatus;
use spec_screens::repeated_calls::{GROUP, MIDDLE, workspaces};
use test_hub::events::{command, printed};

use crate::finding::{find, settle_with_the_match_in_view};
use crate::support::{one_chat, open_on_the_chat};

const RESULT: &str = "output/event/7/0";

#[gpui_kit::test]
fn opening_a_group_indents_each_call_and_lets_it_open_separately(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, workspaces());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the group", |ui| ui.visible(GROUP));
    assert_eq!(ui.label(GROUP).as_deref(), Some("Get workspace, roundhouse, 3 calls"));
    assert!(!ui.has(MIDDLE));
    let diff = "call/event/11/0";
    let left = ui.bounds(diff).origin.x;
    ui.click(GROUP);
    assert!(ui.visible(MIDDLE));
    assert!(!ui.has(RESULT));
    ui.click(MIDDLE);
    assert!(ui.visible(RESULT));
    assert!(!ui.has("output/event/5/0"));
    assert_eq!(ui.bounds(GROUP).origin.x, left);
    assert_eq!(ui.bounds(diff).origin.x, left);
    let indented = ui.bounds(MIDDLE).origin.x;
    assert!(indented > left);
    for id in ["call/event/5/0", "call/event/9/0"] {
        assert_eq!(ui.bounds(id).origin.x, indented);
    }
    ui.click(GROUP);
    assert!(!ui.has(MIDDLE));
    assert!(!ui.has(RESULT));
    assert!(ui.visible(diff));
    ui.click(GROUP);
    assert!(ui.visible(RESULT));
}

#[gpui_kit::test]
fn find_reveals_the_nested_output_in_a_long_group(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    for i in 0..40 {
        let id = format!("call-{i}");
        events.push(command(&id, &id, "git status", None));
        events.push(printed(&id, if i == 34 { "missing receipt" } else { "clean" }));
    }
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("one line for forty commands", |ui| ui.label("calls/event/1/0").as_deref() == Some("Run, 40 calls"));
    find(&mut ui, "receipt");
    ui.wait("the matching output", |ui| ui.visible("output/event/69/0"));
    settle_with_the_match_in_view(&mut ui);
    assert!(!ui.has("output/event/67/0"));
}

#[gpui_kit::test]
fn a_long_group_says_how_many_calls_it_has_before_they_all_load(cx: &mut TestAppContext) {
    let events = (0..700).map(|i| command(&format!("m{i}"), &format!("call-{i}"), "git status", None)).collect();
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("all seven hundred", |ui| ui.label("calls/event/1/0").as_deref() == Some("Run, 700 calls"));
}

#[gpui_kit::test]
fn the_third_call_collapses_the_run_and_the_fourth_keeps_it_open(cx: &mut TestAppContext) {
    let (hub, mut ui) = crate::support::scripted_workspace(cx);
    let (third, fourth) = (hub.gate(), hub.gate());
    let waits = (third.clone(), fourth.clone());
    hub.queue_turn(move |mut turn| {
        let (third, fourth) = waits.clone();
        async move {
            for id in ["one", "two", "three", "four"] {
                if id == "three" {
                    assert!(turn.wait(&third).await);
                }
                if id == "four" {
                    assert!(turn.wait(&fourth).await);
                }
                turn.event(command(id, id, "git status", None));
                turn.event(printed(id, "clean"));
            }
        }
    });
    crate::steering::start_working(&mut ui);
    ui.wait("both commands", |ui| ui.labelled("Run").len() == 2);
    third.open();
    ui.wait("the third command to group the three", |ui| !ui.labelled("Run, 3 calls").is_empty());
    assert!(ui.labelled("Run").is_empty());
    ui.click_label("Run, 3 calls");
    assert_eq!(ui.labelled("Run").len(), 3);
    fourth.open();
    ui.wait("the fourth command inside the open group", |ui| ui.labelled("Run").len() == 4);
    ui.click_label("Run, 4 calls");
    assert!(ui.labelled("Run").is_empty());
}

#![cfg(test)]

use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::event::EventBody;
use protocol::event::diagnostic::{Report, Route};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{text, turn, user_prompt};

use crate::finding::{FRAME, find, settle_with_the_match_in_view};
use crate::support::{Ui, open_on_the_chat};

const TOGGLE: &str = "secondary-shift-d";

fn requested() -> EventBody {
    let fact = Report::CredentialRequested { attempt: 2, route: Route::Hub, can_reuse: Some(true) };
    EventBody::Diagnostic { fact: Box::new(fact) }
}

fn says(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.find_says())
}

#[gpui_kit::test]
fn the_shortcut_shows_the_event_in_one_chat_and_leaves_find_alone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("Private prompt"), [requested(), text("reply", "Private reply")]);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let other = hub.chat(&workspace, SessionStatus::Idle, vec![requested()]);
    let events = hub.events_from(&chat, Seq::FIRST);
    let request = events.iter().find(|e| matches!(e.body, EventBody::Diagnostic { .. })).unwrap();
    let line = SharedString::from(format!("diagnostic-{}", request.seq));
    let copy = SharedString::from(format!("copy-diagnostic-{}", request.seq));
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    assert!(!ui.has(line.clone()));
    find(&mut ui, "access requested");
    ui.wait("the ordinary transcript", |ui| says(ui).as_deref() == Some("No matches"));
    ui.press(TOGGLE);
    assert!(ui.has(line.clone()));
    assert_eq!(says(&ui).as_deref(), Some("No matches"));
    assert!(!ui.has(copy.clone()));
    ui.click(line.clone());
    ui.click(copy);
    let copied = ui.cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(!copied.contains("Private"));
    let details: serde_json::Value = serde_json::from_str(&copied).unwrap();
    assert_eq!(details["chat"], format!("roundhouse://chat/{chat}"));
    assert_eq!(details["seq"], request.seq.get());
    assert_eq!(details["kind"], "credential_requested");
    assert_eq!(details["data"]["attempt"], 2);

    ui.click("hide-diagnostics");
    assert!(!ui.has(line));
    assert_eq!(says(&ui).as_deref(), Some("No matches"));
    ui.press("escape");
    ui.press(TOGGLE);
    assert!(ui.has("hide-diagnostics"));
    ui.click(SharedString::from(format!("chat-{other}")));
    ui.wait("the other chat", |ui| !ui.has("hide-diagnostics"));
}

#[gpui_kit::test]
fn find_counts_only_the_message_when_an_older_page_also_has_a_diagnostic_with_the_same_words(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("What happened?"), [requested(), text("reply", "Access requested")]);
    turn(&mut events, user_prompt("Count."), Vec::from_fn(700, |i| text(&format!("count-{i}"), "next")));
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    assert!(ui.cx.read_entity(&transcript, |t, _| t.event_at(0).is_none()));

    ui.press(TOGGLE);
    find(&mut ui, "Access requested");
    ui.wait("the first page", |ui| ui.cx.read_entity(&transcript, |t, _| t.event_at(0).is_some()));
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
}

#[gpui_kit::test]
fn toggling_after_scrolling_away_from_a_match_keeps_the_same_message_at_the_top(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    let replies = Vec::from_fn(100, |i| text(&format!("count-{i}"), if i == 70 { "needle" } else { "next" }));
    turn(&mut events, user_prompt("Count."), replies);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    find(&mut ui, "needle");
    ui.wait("the match", |ui| says(ui).as_deref() == Some("1 of 1"));
    settle_with_the_match_in_view(&mut ui);
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(30);
        cx.notify();
    });
    ui.settle(FRAME);
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());
    let before = top(&ui);
    assert_eq!(before.row, 30);
    for visible in [true, false] {
        ui.press(TOGGLE);
        ui.settle(FRAME);
        assert_eq!(ui.has("hide-diagnostics"), visible);
        assert_eq!(top(&ui), before);
        assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
    }
}

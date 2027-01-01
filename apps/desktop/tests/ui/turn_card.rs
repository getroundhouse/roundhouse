#![cfg(test)]

use gpui_kit::{SharedString, TestAppContext, px};
use protocol::event::EventBody;
use spec_screens::model_chats::{self, Change};
use test_hub::events::{finished_turn, first_turn, text, user_prompt};
use test_hub::{TestHub, Turn};

use crate::support::Ui;

/// The cache was used a minute before now, and the time is held there. Returns the line the turn ended with.
fn resting_on_a_turn<'a>(cx: &'a mut TestAppContext, said: &[&str]) -> (TestHub, Ui<'a>, SharedString) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = first_turn(user_prompt("Say something"), []);
    events.extend(said.iter().enumerate().map(|(i, said)| text(&format!("msg-{i}"), said)));
    events.push(finished_turn(4, 0.01));
    let line = SharedString::from(format!("turn-end/event/{}/0", events.len()));
    let chat = hub.chat(&workspace, Turn::Idle, events);
    hub.cached(&chat, 1);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("its line", |ui| ui.visible(line.clone()));

    ui.hover(line.clone());
    assert!(!ui.has("turn-card"), "passing over the line shows nothing");
    ui.wait_out_a_tooltip();
    (hub, ui, line)
}

#[gpui_kit::test]
fn resting_on_a_finished_turn_shows_what_it_asked_of_the_model_just_above_its_line(cx: &mut TestAppContext) {
    // Enough lines to put the turn's line low enough for the card to fit above it, each a short one, so there's
    // little text to lay out.
    let lines = Vec::from_fn(16, |i| format!("Line {i} of the answer."));
    let (_hub, mut ui, line) = resting_on_a_turn(cx, &Vec::from_iter(lines.iter().map(String::as_str)));

    assert!(ui.visible("turn-card"), "resting on it does");
    // What the fake hub's turns ask of the model.
    for said in ["Model Opus 5.5", "Input 6", "Output 1.8k", "Cache read 412k", "Cache write 9.6k"] {
        assert_eq!(ui.labelled(said).len(), 1, "{said}");
    }
    assert_eq!(ui.labelled("Cache 59 min left").len(), 1, "what the hub keeps of the turn's request");
    let (card, line) = (ui.bounds("turn-card"), ui.bounds(line));
    assert!(card.bottom() <= line.top() && line.top() - card.bottom() < px(8.0), "just above: {card:?} {line:?}");
    assert!((card.center().x - line.center().x).abs() < px(1.0), "centred on it: {card:?} over {line:?}");
}

#[gpui_kit::test]
fn a_turn_card_with_no_room_above_its_line_opens_just_below_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, line) = resting_on_a_turn(cx, &["hello"]);

    let (card, line) = (ui.bounds("turn-card"), ui.bounds(line));
    assert!(line.top() - card.size.height < px(0.0), "this line is too near the top for the card: {line:?}");
    assert_eq!(card.top() - line.bottom(), look::Space::XSmall.size(), "just below: {card:?} {line:?}");
    assert!((card.center().x - line.center().x).abs() < px(1.0), "still centred on it: {card:?} below {line:?}");
}

#[gpui_kit::test]
fn the_card_can_explain_a_reroute_even_when_the_report_is_outside_the_loaded_log(cx: &mut TestAppContext) {
    let hub = TestHub::builder().adapters_with_static_claude(agents::offers()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = model_chats::finished(Change::BeforeFirstReply);
    events.retain(|body| !matches!(body, EventBody::ModelRerouted(_)));
    let line = SharedString::from(format!("turn-end/event/{}/0", events.len()));
    let chat = hub.chat(&workspace, Turn::Idle, events);
    hub.set_agent(&chat, |s| {
        s.selection.agent = protocol::model::AgentKind::Codex;
        s.selection.model = Change::BeforeFirstReply.codex_model();
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("its line", |ui| ui.visible(line.clone()));
    ui.hover(line);
    ui.wait_out_a_tooltip();

    for said in ["Requested GPT-6 Luna", "Rerouted to GPT-6.2 Sol", "Reported 2s in"] {
        assert_eq!(ui.labelled(said).len(), 1, "{said}");
    }
}

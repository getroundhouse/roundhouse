#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::records::{ArchiveChange, ChangeArchive};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{finished_turn, start_turn, taken, text, turn, user_prompt, within};

use crate::finding::FRAME;
use crate::support::{Ui, archive_elsewhere, one_chat, open_on_the_chat, with_a_chat};

fn long() -> String {
    Vec::from_fn(50, |i| format!("Block {i}.")).join("\n\n")
}

fn jump(cx: &mut TestAppContext, events: Vec<EventBody>) -> (Ui<'_>, TestHub, SessionEvent) {
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let last = hub.events_from(&chat, Seq::default()).pop().unwrap();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.press("secondary-shift-k");
    ui.input("switchyard");
    ui.wait("the preview", |ui| ui.has("go-to-message"));
    ui.click("go-to-message");
    (ui, hub, last)
}

fn deliver(ui: &mut Ui<'_>, hub: &TestHub, last: &mut SessionEvent, body: EventBody) {
    hub.following().send_after(last, body);
    ui.wait("the next event", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.log().through() >= last.seq && t.window_ready())
    });
}

fn found(ui: &Ui<'_>) -> Option<usize> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row())
}

/// Check the current paint. The last position a match reported can outlive the bubble.
#[track_caller]
pub(super) fn highlighted(ui: &mut Ui<'_>, seq: Seq) {
    ui.settle(FRAME);
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            let prompt = window.find(format!("bubble/event/{seq}/0"));
            assert!(prompt.visible());
            let bubble = prompt.bounds().scale(window.scale_factor());
            let fill = look::colors(cx).found_here().into();
            assert!(window.painted_quads().iter().any(|quad| {
                let visible = quad.bounds.intersect(&quad.content_mask.bounds);
                quad.background == fill && !visible.intersect(&bubble).is_empty()
            }));
        })
        .unwrap();
}

#[gpui_kit::test]
fn the_jump_stays_on_the_message_as_the_chat_loads(cx: &mut TestAppContext) {
    let events = vec![within("child", text("other", "Other work")), user_prompt("switchyard")];
    let (mut ui, hub, mut last) = jump(cx, events);
    let prompt = last.seq;
    assert_eq!(found(&ui), Some(1), "at the end, where it waits");
    deliver(&mut ui, &hub, &mut last, taken(prompt));
    highlighted(&mut ui, prompt);
    deliver(&mut ui, &hub, &mut last, text("a", &long()));
    ui.wait_for_the_chat_to_settle();
    highlighted(&mut ui, prompt);
    assert_eq!(found(&ui), Some(1));
}

#[gpui_kit::test]
fn the_jump_shows_the_words_deep_in_a_prompt_that_first_waited_at_the_end(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    start_turn(&mut events, user_prompt("Plan it"));
    events.push(user_prompt(&format!("{}\n\nswitchyard", long())));
    let (mut ui, hub, mut last) = jump(cx, events);
    let prompt = last.seq;
    assert_eq!(found(&ui), Some(3));
    deliver(&mut ui, &hub, &mut last, finished_turn(3, 0.01));
    deliver(&mut ui, &hub, &mut last, taken(prompt));
    deliver(&mut ui, &hub, &mut last, text("a", &long()));
    ui.wait_for_the_chat_to_settle();
    highlighted(&mut ui, prompt);
    assert_eq!(found(&ui), Some(4));
}

#[gpui_kit::test]
fn going_home_while_the_chat_loads_takes_the_place_of_the_jump(cx: &mut TestAppContext) {
    let mut events = Vec::new();
    start_turn(&mut events, user_prompt("Plan it"));
    events.push(text("a", &long()));
    events.push(user_prompt("switchyard"));
    let (mut ui, hub, mut last) = jump(cx, events);
    let prompt = last.seq;
    assert!(ui.visible("bubble/event/4/0"));
    let center = ui.bounds(look::Region::Transcript.id()).center();
    ui.click_at(center);
    ui.press("home");
    ui.settle(FRAME);
    assert!(ui.visible("bubble/event/1/0"));
    assert!(!ui.visible("bubble/event/4/0"));
    deliver(&mut ui, &hub, &mut last, finished_turn(3, 0.01));
    deliver(&mut ui, &hub, &mut last, taken(prompt));
    ui.wait_for_the_chat_to_settle();
    assert!(ui.visible("bubble/event/1/0"));
    assert!(!ui.visible("bubble/event/4/0"));
}

#[gpui_kit::test]
fn opening_a_match_in_a_workspace_deleted_since_the_search_says_it_s_gone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let old = hub.workspace(&project, "maple");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("keep this row"), [text("a", "Sure")]);
    hub.chat(&old, SessionStatus::Idle, events);
    archive_elsewhere(&hub, &old);
    let current = with_a_chat(&hub, &project, "oak");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the active workspace", |ui| ui.pane().is_some());
    ui.press("secondary-k");
    ui.input("keep this row");
    ui.press("enter");
    ui.wait("a preview", |ui| ui.has("go-to-message"));

    let delete =
        ChangeArchive { id: old.clone(), expected: hub.workspace_record(&old).rev, change: ArchiveChange::Delete };
    hub.connect("test").unwrap().call(delete).unwrap();
    ui.wait("the deletion", |ui| ui.view().records().workspace(&old).is_none());
    ui.press("enter");

    ui.wait("the palette to close", |ui| !ui.has_dialog());
    assert_eq!(ui.view().error.as_deref(), Some("This workspace is no longer available."));
    assert_eq!(ui.view().selected(), Some(&current));
}

#[gpui_kit::test]
fn previewing_a_closed_chat_does_not_reopen_it_until_enter(cx: &mut TestAppContext) {
    use protocol::fixtures::events::{replied, turn_ending_with};
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "oak");
    let mut events = Vec::new();
    let answer = "Keep this row in place.";
    turn_ending_with(&mut events, user_prompt("What should happen?"), [text("a", answer)], replied(answer, 1, 0.01));
    turn(&mut events, user_prompt("Count."), (0..700).map(|i| text(&format!("m{i}"), "count")));
    turn(&mut events, user_prompt("An unrelated request."), [text("aside", "Keep this row in view.")]);
    let closed = hub.chat(&workspace, SessionStatus::Idle, events);
    hub.close(&closed, 4);
    let open = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let gate = waiting::Gate::closed();
    let held = gate.clone();
    let connect = hub.connector_allowing(move |request| {
        let loading = (request.method.name == "Transcripts.follow").then(|| held.clone());
        async move {
            if let Some(gate) = loading {
                gate.opened().await;
            }
            true
        }
    });
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    ui.wait("the open chat", |ui| ui.transcript().is_some());
    ui.press("secondary-shift-k");
    ui.input("keep this row");
    ui.wait("the final answer", |ui| ui.has("go-to-message"));
    assert!(!hub.session(&closed).unwrap().is_open());
    assert_eq!(ui.active_chat(), open);
    ui.press("enter");
    ui.wait("the reopened chat before its history arrives", |ui| {
        ui.active_chat() == closed
            && ui
                .transcript()
                .is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.session_id() == &closed && t.event_at(2).is_none()))
    });
    gate.open();
    ui.wait("the rendered reply in the reopened chat", |ui| {
        ui.active_chat() == closed
            && ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.found_row() == Some(2) && t.event_at(2).is_some())
    });
    crate::finding::settle_with_the_match_in_view(&mut ui);
    assert_eq!(hub.asked().count("Transcripts.find"), 0);
    assert!(!ui.has("find-bar"));
    ui.press("secondary-f");
    assert!(ui.has("find-bar"));
}

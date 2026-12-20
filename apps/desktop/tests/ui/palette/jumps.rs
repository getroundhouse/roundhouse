#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::log::PlacedEvents;
use protocol::client::records::{ArchiveChange, ChangeArchive};
use protocol::client::{ClientRequest, ClientResponse};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Place, Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{finished_turn, start_turn, taken, text, user_prompt, within};

use crate::finding::FRAME;
use crate::support::{Ui, archive_elsewhere, one_chat, open_on_the_chat, with_a_chat};

fn long() -> String {
    Vec::from_fn(50, |i| format!("Block {i}.")).join("\n\n")
}

/// Opening the chat gives its length before the subscription delivers all the events.
fn jump(cx: &mut TestAppContext, events: Vec<EventBody>, rows: u64) -> (Ui<'_>, TestHub, SessionEvent) {
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut events = hub.events_from(&chat, Seq::default());
    let last = events.pop().unwrap();
    let first = events.iter().find(|e| e.place == Place::new(1)).unwrap_or(&last).clone();
    hub.wire().respond(
        |r| matches!(r, ClientRequest::SessionReadPlaces(read) if read.limit == 1),
        move |_| {
            Ok(ClientResponse::PlacedEvents(PlacedEvents { events: vec![first.clone()], last_place: Place::new(rows) }))
        },
    );
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    let (known, loaded) = ui.cx.read_entity(&transcript, |t, _| (t.row_count(), t.loaded_events()));
    assert_eq!((known, loaded), (usize::try_from(rows).unwrap(), usize::try_from(last.place.get()).unwrap()));
    ui.press("secondary-shift-k");
    ui.input("switchyard");
    ui.wait("the preview", |ui| ui.has("go-to-message"));
    ui.click("go-to-message");
    (ui, hub, last)
}

fn deliver(ui: &mut Ui<'_>, hub: &TestHub, last: &mut SessionEvent, body: EventBody) {
    hub.following().send_after(last, body);
    let row = ui.row_of(last);
    ui.wait("the next event", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.drawn_event_at(row).is_some_and(|e| e.seq == last.seq))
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
    let (mut ui, hub, mut last) = jump(cx, events, 3);
    let prompt = last.seq;
    assert_eq!(found(&ui), Some(0));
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
    let (mut ui, hub, mut last) = jump(cx, events, 6);
    let prompt = last.seq;
    assert_eq!(found(&ui), Some(6));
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
    let (mut ui, hub, mut last) = jump(cx, events, 6);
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
    test_hub::events::turn(&mut events, user_prompt("keep this row"), [text("a", "Sure")]);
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

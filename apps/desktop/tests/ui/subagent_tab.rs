//! The subagent tab, on chats made up for a fake hub.

#![cfg(test)]

use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::capability::calls::call::Runs;
use protocol::event::EventBody;
use protocol::model::SessionStatus;
use test_hub::TestHub;
use test_hub::events::{
    command, first_turn, launched, printed, replied, subagent, subagent_ended, subagent_started, subagents_listed,
    text, user_prompt, within,
};

use crate::subagents::showing;
use crate::support::{Ui, one_chat, open_on_the_chat};

const ASKED: &str = "Look around.";

/// A subagent's call, from its start to its end, with what it `did` between, as the hub records them from Claude.
fn subagent_that(
    call: &str,
    described: &str,
    did: impl IntoIterator<Item = EventBody>,
    report: &str,
) -> Vec<EventBody> {
    let mut events = vec![
        subagent(&format!("msg-{call}"), call, "Explore", described, ASKED, Runs::Background),
        launched(call),
        subagent_started(call, "Explore", described, ASKED),
        subagents_listed(&[(call, described)]),
    ];
    events.extend(did.into_iter().map(|event| within(call, event)));
    events.extend([subagent_ended(call, report, 1_000), subagents_listed(&[])]);
    events
}

/// A command the subagent described as `did`, which its line in the tab is labelled.
fn ran(call: &str, did: &str) -> [EventBody; 2] {
    let id = format!("{call}-ran");
    [command(&format!("msg-{id}"), &id, "ls", Some(did)), printed(&id, "README.md")]
}

fn open_button(call: &str) -> SharedString {
    SharedString::from(format!("open-subagent/{call}"))
}

fn open_on_subagents(cx: &mut TestAppContext, subagents: Vec<EventBody>) -> (TestHub, Ui<'_>) {
    let mut did = subagents;
    did.extend([text("msg-done", "done"), replied("done", 2, 0.01)]);
    let (hub, chat) = one_chat(SessionStatus::Idle, first_turn(user_prompt("Look into the signals."), did));
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui)
}

#[gpui_kit::test]
fn opening_another_subagent_shows_it_in_the_tab_the_first_was_in(cx: &mut TestAppContext) {
    let (first, second) = ("toolu-first", "toolu-second");
    let (listed, read) = ("List what's here", "Read the timetable");
    let mut subagents = subagent_that(first, "Look around", ran(first, listed), "Done.");
    subagents.extend(subagent_that(second, "Check the timetable", ran(second, read), "Done."));
    let (_hub, mut ui) = open_on_subagents(cx, subagents);
    let chat = ui.active_chat();
    ui.wait("each subagent's button", |ui| ui.has(open_button(first)) && ui.has(open_button(second)));
    ui.click(open_button(first));
    ui.wait("the first subagent's work", |ui| ui.labelled(listed).len() == 1);
    assert_eq!(ui.labelled("Subagent: Look around").len(), 1, "{}", ui.texts_shown());

    ui.show_chat(&chat);
    ui.click(open_button(second));

    ui.wait("the second subagent's work", |ui| ui.labelled(read).len() == 1);
    assert_eq!(showing(&ui), Showing::Subagent);
    assert!(ui.labelled(listed).is_empty(), "in place of the first's work");
    assert_eq!(ui.labelled("Subagent: Check the timetable").len(), 1, "the tab is the second's now");
    assert!(ui.labelled("Subagent: Look around").is_empty(), "and the first has none: {}", ui.texts_shown());
}

#[gpui_kit::test]
fn a_diagram_in_a_subagents_last_words_shows_once_in_its_report(cx: &mut TestAppContext) {
    let call = "toolu-plan";
    let report = "```mermaid\nflowchart LR\n  A[Arrive] --> B[Depart]\n```";
    let subagent = subagent_that(call, "Draw the route", [text("msg-route", report)], report);
    let (_hub, mut ui) = open_on_subagents(cx, subagent);
    ui.wait("the subagent's button", |ui| ui.has(open_button(call)));

    ui.click(open_button(call));

    ui.wait("the diagram in the report", |ui| ui.shown("report/").len() == 1 && ui.shown("diagram/").len() == 1);
    assert!(ui.shown("code-block-actions").is_empty());
}

#[gpui_kit::test]
fn the_subagent_tab_s_band_stays_in_view_however_far_its_work_scrolls(cx: &mut TestAppContext) {
    let call = "toolu-long";
    // More than the window is tall, so the tab has a long way to scroll.
    let wrote = |n: usize| {
        let entry = format!("Entry {n}: the signal box keeps a ledger of every train that passes the junction.");
        text(&format!("msg-entry-{n}"), &entry)
    };
    let (_hub, mut ui) = open_on_subagents(cx, subagent_that(call, "Read the ledger", (0..80).map(wrote), "Done."));
    ui.wait("the subagent's button", |ui| ui.has(open_button(call)));
    ui.click(open_button(call));
    ui.wait("the subagent tab's band", |ui| showing(ui) == Showing::Subagent && ui.has("subagent-band-chat"));
    let tab = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.subagent_transcript()).unwrap();
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&tab, |t, _| t.list().top());
    // The tab opens at its end, once its work has come.
    ui.wait("the subagent's work, at its end", |ui| top(ui).row > 40);
    let (band, at_the_end) = (ui.bounds("subagent-band-chat"), top(&ui));

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(600.0))));

    assert_ne!(top(&ui), at_the_end, "its work scrolled");
    assert_eq!(ui.bounds("subagent-band-chat"), band, "under the band, which stays where it was");
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(100_000.0))));
    assert_eq!(top(&ui).row, 0, "all the way to its start");
    assert_eq!(ui.bounds("subagent-band-chat"), band);
}

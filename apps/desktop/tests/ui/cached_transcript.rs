//! The transcript is cached, so a frame draws it again only once it's been told it changed.

#![cfg(test)]

use client_transcript::Transcript;
use gpui_kit::{AppContext as _, Context, Entity, TestAppContext};
use protocol::capability::Capabilities;
use protocol::model::{RunCapabilities, RunId};
use test_hub::Turn;
use test_hub::events::{first_turn, text, user_prompt};

use crate::support::{Ui, one_chat, open_on_the_chat};

fn draws_rows<T>(
    ui: &mut Ui<'_>,
    transcript: &Entity<Transcript>,
    change: impl FnOnce(&mut Transcript, &mut Context<Transcript>) -> T,
) -> bool {
    let drawn = |ui: &Ui<'_>| ui.cx.read_entity(transcript, |t, _| t.list().rows_drawn());
    let before = drawn(ui);
    ui.cx.update_entity(transcript, change);
    // And what's around it, so the window draws whether or not the transcript said it changed.
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |_, cx| cx.notify());
    ui.frame();
    drawn(ui) > before
}

#[gpui_kit::test]
fn what_changes_how_its_rows_are_drawn_draws_the_transcript_again(cx: &mut TestAppContext) {
    let events = first_turn(user_prompt("Keep the ledger."), [text("msg-0", "The ledger is kept.")]);
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    ui.wait("every row measured", |ui| ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure()) == 0);
    assert!(!draws_rows(&mut ui, &transcript, |_, _| {}), "drawn again with nothing changed, so not cached");

    let claims = Capabilities::default();
    assert_ne!(hub.controls(&chat).agent.capabilities.as_ref().map(|run| &*run.claims), Some(&claims));
    let before = ui.cx.read_entity(&transcript, |t, _| t.list().rows_drawn());
    hub.set_agent(&chat, |agent| agent.capabilities = Some(RunCapabilities::new(RunId::new(1), claims.clone())));
    ui.wait("the run's claims to redraw the rows", |ui| {
        ui.cx.read_entity(&transcript, |t, _| {
            t.controls().is_some_and(|chat| chat.agent.capabilities.as_ref().map(|run| &*run.claims) == Some(&claims))
                && t.list().rows_drawn() > before
        })
    });

    let mut agent = protocol::fixtures::claude();
    draws_rows(&mut ui, &transcript, |t, cx| t.set_agent(Some(&agent), cx));
    assert_ne!(agent.capabilities, claims);
    agent.capabilities = claims;
    assert!(draws_rows(&mut ui, &transcript, |t, cx| t.set_agent(Some(&agent), cx)), "the kind's claims");
}

use client_core::fake_hub::events::{first_turn, mcp, mcp_said, replied, text, user_prompt};
use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext};
use protocol::model::{Rev, SessionId, SessionStatus};
use serde_json::json;
use transcript::ProposalView;

use super::support::{hearing, hold_option_space, let_go, live, ready, say};
use crate::subagents::showing;
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

/// Opens a fake hub holding one proposal on a chat, opens its tab, chooses the first option, and puts focus in the
/// note field.
pub(super) fn open_in_the_note(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Entity<ProposalView>, SessionId) {
    let call = "toolu-p1";
    let id = "prop-1";
    let title = "Holding a train";
    let did = vec![
        mcp("m0", call, "roundhouse", "propose", json!({ "title": title })),
        mcp_said(call, &format!("Proposed \"{title}\" as {id}."), false),
        text("done", "done"),
        replied("done", 2, 0.01),
    ];
    let (mut world, chat) = one_chat(SessionStatus::Idle, first_turn(user_prompt("propose"), did));
    world.accept_submissions = true;
    let session = world.sessions.iter().find(|s| s.id == chat).unwrap();
    let mut first = spec_screens::proposal_chats::first(None);
    first.call = Some(call.into());
    first.proposed.title = title.into();
    first.proposed.context = "Trains wait a minute.".into();
    first.proposed.questions[0].options.truncate(2);
    let mut proposal = spec_screens::proposal_chats::proposal(session, vec![first]);
    proposal.id = id.into();
    proposal.rev = Rev::new(2);
    world.proposals.insert(chat.clone(), vec![proposal]);
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    let open = SharedString::from(format!("open-proposal/{id}"));
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("input-state");
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.proposal_tab_view()).unwrap();
    (fake, ui, view, chat)
}

#[gpui_kit::test]
fn a_dictated_note_goes_with_the_answer_once_its_last_words_are_in(cx: &mut TestAppContext) {
    let (_fake, mut ui, _view, chat) = open_in_the_note(cx);
    let engine = ready(&mut ui);
    ui.input("Please");

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    assert!(!ui.has("send-proposal-answer"), "the recording's controls in place of Send");
    let workspace = ui.view().records().workspaces().last().unwrap().name.clone();
    assert!(engine.last_hints().words().contains(&workspace), "the workspace's words, from the pane");
    ui.press("enter");

    let answered = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.choice().cloned();
    ui.wait("the answer's record", |ui| answered(ui).is_some());
    assert_eq!(answered(&mut ui).unwrap().note, "Please Fix the test. In hub.", "with its last words");
    let_go(&mut ui);
    assert!(live(&mut ui).is_none());
}

#[gpui_kit::test]
fn leaving_the_tab_ends_the_notes_recording_and_keeps_only_what_went_in(cx: &mut TestAppContext) {
    let (_fake, mut ui, view, _) = open_in_the_note(cx);
    let engine = ready(&mut ui);

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.click("proposal-band-chat");
    let_go(&mut ui);

    assert_eq!(showing(&ui), Showing::Chat);
    assert!(!ui.cx.read_entity(&view, ProposalView::dictating), "nothing dictated out of sight");
    assert_eq!(ui.cx.read_entity(&view, ProposalView::note_text), "Fix the test.");
}

use client_transcript::ProposalView;
use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext};
use protocol::model::{SessionId, SessionStatus};
use spec_screens::proposal_chats;
use test_hub::TestHub;

use super::support::{hearing, hold_option_space, let_go, live, ready, say};
use crate::subagents::showing;
use crate::support::{Ui, one_chat, open_on_the_chat};

/// Opens an in-memory hub holding one proposal on a chat, opens its tab, chooses the first option, and puts focus in
/// the note field.
pub(super) fn open_in_the_note(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Entity<ProposalView>, SessionId) {
    let (hub, chat) = one_chat(SessionStatus::Idle, proposal_chats::events());
    let session = hub.session(&chat).unwrap();
    hub.add_proposal(&proposal_chats::proposal(&session, vec![proposal_chats::first(None)]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let open = SharedString::from(format!("open-proposal/{}", proposal_chats::ID));
    ui.wait("the line's Open", |ui| ui.has(open.clone()));
    ui.click(open);
    ui.wait("the proposal tab", |ui| showing(ui) == Showing::Proposal);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.proposal_tab_view()).unwrap();
    (hub, ui, view, chat)
}

#[gpui_kit::test]
fn a_written_answer_sends_the_link_and_last_words_separately_from_the_note(cx: &mut TestAppContext) {
    use protocol::model::{ProposalPart, Response};

    let (hub, mut ui) = crate::support::scripted_workspace(cx);
    let open = crate::proposals::a_proposal(&hub, &mut ui);
    let chat = ui.active_chat();
    ui.click(open);
    ui.wait("the answer field", |ui| ui.has("proposal-written-0"));
    ui.click(crate::proposal_rounds::outline(4));
    ui.click("proposal-written-0");
    let text = format!("See {}", protocol::link::Link::Session(chat.clone()));
    ui.paste_text(&text);
    assert!(ui.has(("prompt-link", 4usize)));
    ui.press("enter");
    let engine = ready(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    assert!(ui.visible(dictation_ui::STOP) && ui.visible(dictation_ui::CANCEL));
    ui.click("send-proposal-answer");

    let sent = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.clone();
    ui.wait("the answer with its last words", |ui| sent(ui).is_some());
    let Some(Response::Replied(reply)) = sent(&mut ui) else { panic!("{:?}", sent(&mut ui)) };
    assert_eq!(reply.answers, [ProposalPart::Written { text: format!("{text}\nFix the test. In hub.") }]);
    assert!(reply.note.is_empty());
    let_go(&mut ui);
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

#[gpui_kit::test]
fn enter_sends_a_dictated_proposal_note_even_without_a_choice(cx: &mut TestAppContext) {
    use protocol::model::{ProposalPart, Response};

    let (_hub, mut ui, _view, chat) = open_in_the_note(cx);
    ui.click("choose-0-0");
    ui.click("proposal-note");
    assert!(ui.off("send-proposal-answer"));
    let engine = ready(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.press("enter");

    let sent = |ui: &mut Ui<'_>| ui.view().records().proposals(&chat)[0].current.response.clone();
    ui.wait("the note by itself", |ui| sent(ui).is_some());
    let Some(Response::Replied(reply)) = sent(&mut ui) else { panic!("{:?}", sent(&mut ui)) };
    assert_eq!(reply.answers, [ProposalPart::Undecided]);
    assert_eq!(reply.note, "Fix the test. In hub.");
    let_go(&mut ui);
}

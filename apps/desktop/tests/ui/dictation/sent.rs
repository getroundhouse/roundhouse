use desktop::app::HubSource;
use desktop::dictating::{DELETE_RECORDINGS, RECORDINGS_STATUS};
use desktop::workspace_pane::{CONVERSATION_BAR, SPACE_TALKS_AFTER};
use dictation::fake::FakeEngine;
use gpui_kit::{ScrollDelta, SharedString, TestAppContext, point, px};
use kept_recordings::{Field, SENT, Sent};
use protocol::fixtures::{approval_request, asking, question};
use protocol::model::SessionStatus;
use test_hub::events::{first_turn, user_prompt};

use super::comments::{SIGNALS_PATCH, open_diff};
use super::conversation::in_conversation_mode;
use super::holding_space::{hold_for, hold_space_to_listen};
use super::keeping::folder;
use super::proposals::open_in_the_note;
use super::queue::edit_first;
use super::support::{
    attach_agent, ended, hearing, hold_option_space, let_go, on_the_keyboard, open_accepting, open_voice_settings,
    open_with_a_repo, press_space, ready, say, sent, type_keys,
};
use crate::queue::queued;
use crate::support::{Ui, one_chat, open_on_the_chat};

fn keep(ui: &mut Ui, on: bool) {
    ui.cx.update(|cx| desktop::dictating::keep_recordings(on, cx));
}

/// Where there's already a folder, so something kept that shouldn't be is seen.
fn keep_in_its_folder(ui: &mut Ui, hub: &HubSource) {
    std::fs::create_dir_all(folder(hub)).unwrap();
    keep(ui, true);
}

fn all_sent(hub: &HubSource) -> Vec<Sent> {
    let lines = std::fs::read_to_string(folder(hub).join(SENT)).unwrap_or_default();
    lines.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn sent_is(ui: &mut Ui, hub: &HubSource, texts: &[&str]) -> Vec<Sent> {
    ui.wait("what was sent to be kept", |_| all_sent(hub).len() >= texts.len());
    let sent = all_sent(hub);
    assert_eq!(sent.iter().map(|sent| sent.text.as_str()).collect::<Vec<_>>(), texts);
    sent
}

fn dictate(ui: &mut Ui, engine: &FakeEngine) {
    hold_option_space(ui);
    say(ui, engine, "fix the test");
    let_go(ui);
    ended(ui);
}

fn send(ui: &mut Ui, text: &str) {
    ui.input(text);
    ui.press("enter");
    ui.wait("the composer to empty", |ui| ui.composer_text().is_empty());
}

#[gpui_kit::test]
fn a_prompt_is_kept_whole_once_for_what_was_dictated_into_it_and_never_when_only_typed(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_accepting(cx, SessionStatus::Idle);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    send(&mut ui, "say:only typed");

    ui.input("say: Please");
    dictate(&mut ui, &engine);
    ui.wait("the first to go in", |ui| ui.composer_text().ends_with("Fix the test."));
    ui.input(" Then");
    dictate(&mut ui, &engine);
    ui.wait("the second to go in", |ui| ui.composer_text().ends_with("Then Fix the test."));
    send(&mut ui, " today");
    send(&mut ui, "say:typed after");
    // Dictated, and then deleted: nothing's kept of it, and the next is only typed.
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    ui.press("secondary-a");
    send(&mut ui, "say:in place of it");
    send(&mut ui, "say:typed again");
    dictate(&mut ui, &engine);
    ui.wait("it to go in again", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");

    let whole = "say: Please Fix the test. Then Fix the test. today";
    let sent = sent_is(&mut ui, &source, &[whole, "say:in place of it", "Fix the test."]);
    let chat = ui.active_chat().to_string();
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.as_ref(), from.said_out_loud), (Field::Composer, Some(&chat), false));
    assert!(from.workspace.is_some());
}

#[gpui_kit::test]
fn a_queued_prompt_is_kept_as_one_sent_is(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_accepting(cx, SessionStatus::Running);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);

    ui.input("say:only typed");
    ui.press("secondary-enter");
    ui.wait("the queue to have it", |ui| queued(ui).len() == 1);
    ui.input("say: Please");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| ui.composer_text().ends_with("Fix the test."));
    ui.press("secondary-enter");

    sent_is(&mut ui, &source, &["say: Please Fix the test."]);
}

#[gpui_kit::test]
fn a_discarded_queue_edit_does_not_keep_the_next_typed_edit_as_its_recording(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_accepting(cx, SessionStatus::Running);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.input("Check");
    ui.press("secondary-enter");
    ui.wait("the prompt in the queue", |ui| queued(ui).len() == 1);

    edit_first(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.press("escape");
    let_go(&mut ui);
    ui.press("escape");
    edit_first(&mut ui);
    ui.press("secondary-a");
    ui.input("Only typed");
    ui.press("enter");
    ui.wait("the typed edit", |ui| queued(ui)[0].prompt.text == "Only typed");

    edit_first(&mut ui);
    ui.press("secondary-a");
    ui.input("Please");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    ui.press("enter");
    let_go(&mut ui);
    ui.wait("the dictated edit", |ui| queued(ui)[0].prompt.text == "Please Fix the test.");
    let sent = sent_is(&mut ui, &source, &["Please Fix the test."]);
    assert_eq!(sent[0].from.field, Field::QueuedPrompt);
}

#[gpui_kit::test]
fn whats_said_in_conversation_mode_is_kept_apart_from_whats_typed(cx: &mut TestAppContext) {
    let (_hub, mut ui, engine, _) = in_conversation_mode(cx);
    let source = ui.source().clone();
    keep_in_its_folder(&mut ui, &source);

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ended(&mut ui);
    ui.wait("it to be sent", |ui| sent(ui));

    let sent = sent_is(&mut ui, &source, &["Fix the flaky test."]);
    assert!(sent[0].from.said_out_loud);
    type_keys(&mut ui, "a", "a");
    ui.wait("the composer to come back", |ui| !ui.has(CONVERSATION_BAR) && ui.composer_text() == "a");
    send(&mut ui, "");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");
    let sent = sent_is(&mut ui, &source, &["Fix the flaky test.", "Fix the test."]);
    assert!(!sent[1].from.said_out_loud);
}

#[gpui_kit::test]
fn what_was_typed_and_dictated_to_start_a_workspace_is_kept(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_with_a_repo(cx);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    let create = |ui: &mut Ui| {
        let before = ui.view().records().workspaces().len();
        ui.press("enter");
        ui.wait_for_a_new_workspace(before);
    };
    ui.open_new_workspace();
    ui.input("say:only typed");
    create(&mut ui);

    ui.open_new_workspace();
    ui.input("say:");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| ui.dialog_text() == "say: Fix the test.");
    create(&mut ui);

    let sent = sent_is(&mut ui, &source, &["say: Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.workspace.as_ref(), from.chat.as_ref()), (Field::NewWorkspace, None, None));
}

#[gpui_kit::test]
fn a_comment_dictated_is_kept(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, workspace) = open_diff(cx, SIGNALS_PATCH, None);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.open_diff_of(&diff, "signals.txt");
    ui.start_comment(&diff, "signals.txt", 1);
    ui.input("Only typed");
    ui.press("enter");
    ui.wait("the comment", |ui| ui.comments(&diff).len() == 1);

    ui.start_comment(&diff, "signals.txt", 2);
    ui.input("Please");
    dictate(&mut ui, &engine);
    ui.press("enter");
    ui.wait("the second comment", |ui| ui.comments(&diff).len() == 2);

    let sent = sent_is(&mut ui, &source, &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.workspace.as_deref()), (Field::DiffComment, Some(workspace.as_str())));
}

#[gpui_kit::test]
fn an_answer_dictated_is_kept_and_one_only_typed_is_not(cx: &mut TestAppContext) {
    let events = first_turn(
        user_prompt("ask"),
        [approval_request("approval-1", asking(vec![question("First?", &["One", "Two"], false)])).into()],
    );
    let (hub, chat) = one_chat(SessionStatus::WaitingApproval, events);
    let (worker, run) = attach_agent(&hub, &chat);
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let source = ui.source().clone();
    ui.wait("the first question", |ui| ui.has("question-other"));
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.click("question-other");
    ui.input("Only typed");
    ui.press("enter");
    ui.wait("the first answer", |_| asked.count("session_decide") == 1);
    ui.wait_for_every_call();

    assert!(worker.emit_agent_event(
        chat.clone(),
        run,
        approval_request("approval-2", asking(vec![question("What next?", &["One", "Two"], false)])).into(),
    ));
    ui.wait("the second question", |ui| ui.shows_label("question-text", "What next?"));
    ui.click("question-other");
    ui.input("Please");
    dictate(&mut ui, &engine);
    ui.press("enter");

    ui.wait("the answer", |_| asked.count("session_decide") == 2);
    let sent = sent_is(&mut ui, &source, &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.clone()), (Field::Answer, Some(chat.to_string())));
    assert!(from.workspace.is_some());
}

#[gpui_kit::test]
fn a_secret_answer_stays_out_of_the_recording_of_the_other_answer(cx: &mut TestAppContext) {
    let mut secret = question("Secret?", &[], false);
    secret.typed = protocol::capability::asking::TypedAnswer::Secret;
    let questions = asking(vec![question("What next?", &["One", "Two"], false), secret]);
    let events = first_turn(user_prompt("ask"), [approval_request("approval-1", questions).into()]);
    let (hub, chat) = one_chat(SessionStatus::WaitingApproval, events);
    attach_agent(&hub, &chat);
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let source = ui.source().clone();
    ui.wait("the first question", |ui| ui.has("question-other"));
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.click("question-other");
    dictate(&mut ui, &engine);
    ui.press("enter");
    ui.wait("the secret question", |ui| ui.shows_label("question-text", "Secret?"));
    ui.click("question-other");
    ui.input("sample");
    ui.press("enter");
    ui.wait("both answers", |_| asked.count("session_decide") == 1);
    assert_eq!(asked.last("session_decide").unwrap()["decision"]["answers"][1]["typed"], "sample");
    sent_is(&mut ui, &source, &["Fix the test."]);
}

#[gpui_kit::test]
fn a_dictated_proposal_answer_is_kept_separately_from_a_typed_note(cx: &mut TestAppContext) {
    let (hub, mut ui) = crate::support::scripted_workspace(cx);
    let open = crate::proposals::a_proposal(&hub, &mut ui);
    ui.click(open);
    ui.wait("the answer field", |ui| ui.has("proposal-written-0"));
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.click(crate::proposal_rounds::outline(4));
    ui.click("proposal-written-0");
    dictate(&mut ui, &engine);
    ui.click("proposal-note");
    ui.input("I can try it tomorrow.");
    ui.click("send-proposal-answer");

    let sent = sent_is(&mut ui, &source, &["Fix the test."]);
    assert_eq!(sent[0].from.field, Field::ProposalAnswer);
}

#[gpui_kit::test]
fn a_proposals_note_dictated_is_kept(cx: &mut TestAppContext) {
    let (_hub, mut ui, _view, chat) = open_in_the_note(cx);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, &source);
    ui.input("Please");
    dictate(&mut ui, &engine);
    ui.click("send-proposal-answer");

    let sent = sent_is(&mut ui, &source, &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.clone()), (Field::ProposalNote, Some(chat.to_string())));
}

#[gpui_kit::test]
fn nothing_sent_is_kept_for_what_wasnt_dictated_was_let_go_of_turned_off_or_deleted(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_accepting(cx, SessionStatus::Idle);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    // Dictated while it was off.
    dictate(&mut ui, &engine);
    keep_in_its_folder(&mut ui, &source);
    send(&mut ui, "say:dictated while off");

    // Let go of before it dictated.
    hold_space_to_listen(&mut ui);
    say(&mut ui, &engine, "fix the test");
    let_go(&mut ui);
    send(&mut ui, "say:a short press");

    // Turned off, and on again.
    dictate(&mut ui, &engine);
    keep(&mut ui, false);
    keep(&mut ui, true);
    send(&mut ui, "say:turned off since");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");
    sent_is(&mut ui, &source, &["Fix the test."]);

    // Deleted.
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    open_voice_settings(&mut ui);
    ui.scroll("settings-body", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    ui.wait("how much room they take", |ui| ui.has(RECORDINGS_STATUS));
    ui.click(DELETE_RECORDINGS);
    ui.click(SharedString::from(format!("{DELETE_RECORDINGS}-act")));
    ui.wait("them to go", |ui| !ui.has(RECORDINGS_STATUS));
    assert!(!folder(&source).exists());
    ui.press("escape");
    keep_in_its_folder(&mut ui, &source);
    send(&mut ui, "say:deleted since");

    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");
    sent_is(&mut ui, &source, &["Fix the test."]);
}

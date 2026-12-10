use client_core::fake_hub::World;
use client_core::fake_hub::events::{first_turn, user_prompt};
use desktop::app::HubSource;
use desktop::dictating::{DELETE_RECORDINGS, RECORDINGS_STATUS};
use desktop::workspace_pane::{CONVERSATION_BAR, SPACE_TALKS_AFTER};
use dictation::fake::FakeEngine;
use gpui_kit::{ScrollDelta, SharedString, TestAppContext, point, px};
use kept_recordings::{Field, SENT, Sent};
use protocol::capability::approvals::Decision;
use protocol::capability::asking::QuestionAnswer;
use protocol::fixtures::{approval_request, asking, decided, question};
use protocol::model::{OpenApproval, Record, Rev, Seq, Session, SessionStatus};

use super::comments::{SIGNALS_PATCH, open_diff};
use super::conversation::{in_conversation_mode, spoken};
use super::holding_space::{hold_for, hold_space_to_listen};
use super::keeping::folder;
use super::proposals::open_in_the_note;
use super::support::{
    ended, hold_option_space, let_go, on_the_keyboard, open_voice_settings, press_space, ready, say, type_keys,
};
use crate::queue::queued;
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

fn open_chat(cx: &mut TestAppContext, status: SessionStatus) -> (FakeHub, Ui<'_>) {
    let (mut world, chat) = one_chat(status, Vec::new());
    world.accept_submissions = true;
    open_on_the_chat(cx, world, &chat)
}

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
    let (fake, mut ui) = open_chat(cx, SessionStatus::Idle);
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());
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
    let sent = sent_is(&mut ui, fake.source(), &[whole, "say:in place of it", "Fix the test."]);
    let chat = ui.active_chat().to_string();
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.as_ref(), from.said_out_loud), (Field::Composer, Some(&chat), false));
    assert!(from.workspace.is_some());
}

#[gpui_kit::test]
fn a_queued_prompt_is_kept_as_one_sent_is(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_chat(cx, SessionStatus::Running);
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());

    ui.input("say:only typed");
    ui.press("secondary-enter");
    ui.wait("the queue to have it", |ui| queued(ui).len() == 1);
    ui.input("say: Please");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| ui.composer_text().ends_with("Fix the test."));
    ui.press("secondary-enter");

    sent_is(&mut ui, fake.source(), &["say: Please Fix the test."]);
}

#[gpui_kit::test]
fn whats_said_in_conversation_mode_is_kept_apart_from_whats_typed(cx: &mut TestAppContext) {
    let (fake, mut ui, engine, asked) = in_conversation_mode(cx);
    keep_in_its_folder(&mut ui, fake.source());

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ended(&mut ui);
    ui.wait("it to be sent", |_| spoken(&asked).is_some());

    let sent = sent_is(&mut ui, fake.source(), &["Fix the flaky test."]);
    assert!(sent[0].from.said_out_loud);
    type_keys(&mut ui, "a", "a");
    ui.wait("the composer to come back", |ui| !ui.has(CONVERSATION_BAR) && ui.composer_text() == "a");
    send(&mut ui, "");
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");
    let sent = sent_is(&mut ui, fake.source(), &["Fix the flaky test.", "Fix the test."]);
    assert!(!sent[1].from.said_out_loud);
}

#[gpui_kit::test]
fn what_was_typed_and_dictated_to_start_a_workspace_is_kept(cx: &mut TestAppContext) {
    let mut world = World::default();
    world.accept_submissions = true;
    world.repo("signals");
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the repository", |ui| !ui.view().records().repos().is_empty());
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());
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

    let sent = sent_is(&mut ui, fake.source(), &["say: Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.workspace.as_ref(), from.chat.as_ref()), (Field::NewWorkspace, None, None));
}

#[gpui_kit::test]
fn a_comment_dictated_is_kept(cx: &mut TestAppContext) {
    let (fake, mut ui, diff, workspace) = open_diff(cx, SIGNALS_PATCH, None);
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());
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

    let sent = sent_is(&mut ui, fake.source(), &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.workspace.as_deref()), (Field::DiffComment, Some(workspace.as_str())));
}

#[gpui_kit::test]
fn an_answer_dictated_is_kept_and_one_only_typed_is_not(cx: &mut TestAppContext) {
    let events = first_turn(
        user_prompt("ask"),
        [approval_request("approval-1", asking(vec![question("First?", &["One", "Two"], false)])).into()],
    );
    let (mut world, chat) = one_chat(SessionStatus::WaitingApproval, events);
    world.accept_submissions = true;
    let (following, asked) = (world.following.clone(), world.asked.clone());
    let mut last = world.events_from(&chat, Seq::new(1)).last().unwrap().clone();
    let session = world.sessions.iter().find(|s| s.id == chat).unwrap().clone();
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the first question", |ui| ui.has("question-other"));
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());
    ui.click("question-other");
    ui.input("Only typed");
    ui.press("enter");
    ui.wait("the first answer", |_| asked.count("session_decide") == 1);

    following.send_after(
        &mut last,
        decided(
            "approval-1",
            Decision::Answer { answers: vec![QuestionAnswer { picked: Vec::new(), typed: Some("Only typed".into()) }] },
        ),
    );
    let second = following.send_after(
        &mut last,
        approval_request("approval-2", asking(vec![question("What next?", &["One", "Two"], false)])).into(),
    );
    ui.view().feed().unwrap().take_record(Record::Session(Session {
        status: SessionStatus::WaitingApproval,
        last_seq: second.seq,
        open_approvals: vec![OpenApproval { seq: second.seq, approval_id: "approval-2".into() }],
        rev: Rev::new(10),
        ..session
    }));
    ui.wait("the second question", |ui| ui.shows_label("question-text", "What next?"));
    ui.click("question-other");
    ui.input("Please");
    dictate(&mut ui, &engine);
    ui.press("enter");

    ui.wait("the answer", |_| asked.count("session_decide") == 2);
    let sent = sent_is(&mut ui, fake.source(), &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.clone()), (Field::Answer, Some(chat.to_string())));
    assert!(from.workspace.is_some());
}

#[gpui_kit::test]
fn a_proposals_note_dictated_is_kept(cx: &mut TestAppContext) {
    let (fake, mut ui, _view, chat) = open_in_the_note(cx);
    let engine = ready(&mut ui);
    keep_in_its_folder(&mut ui, fake.source());
    ui.input("Please");
    dictate(&mut ui, &engine);
    ui.click("send-proposal-answer");

    let sent = sent_is(&mut ui, fake.source(), &["Please Fix the test."]);
    let from = &sent[0].from;
    assert_eq!((from.field, from.chat.clone()), (Field::ProposalNote, Some(chat.to_string())));
}

#[gpui_kit::test]
fn nothing_sent_is_kept_for_what_wasnt_dictated_was_let_go_of_turned_off_or_deleted(cx: &mut TestAppContext) {
    let (fake, mut ui) = open_chat(cx, SessionStatus::Idle);
    let engine = ready(&mut ui);
    // Dictated while it was off.
    dictate(&mut ui, &engine);
    keep_in_its_folder(&mut ui, fake.source());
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
    sent_is(&mut ui, fake.source(), &["Fix the test."]);

    // Deleted.
    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    open_voice_settings(&mut ui);
    ui.scroll("settings-body", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    ui.wait("how much room they take", |ui| ui.has(RECORDINGS_STATUS));
    ui.click(DELETE_RECORDINGS);
    ui.click(SharedString::from(format!("{DELETE_RECORDINGS}-act")));
    ui.wait("them to go", |ui| !ui.has(RECORDINGS_STATUS));
    assert!(!folder(fake.source()).exists());
    ui.press("escape");
    keep_in_its_folder(&mut ui, fake.source());
    send(&mut ui, "say:deleted since");

    dictate(&mut ui, &engine);
    ui.wait("it to go in", |ui| !ui.composer_text().is_empty());
    send(&mut ui, "");
    sent_is(&mut ui, fake.source(), &["Fix the test."]);
}

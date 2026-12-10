use client_core::fake_hub::NOW_MS;
use desktop::app::Linking;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::approvals::Decision;
use protocol::capability::asking::QuestionAnswer;
use protocol::event::SessionEvent;
use protocol::fixtures::{approval_request, asking, decided, event, question};
use protocol::model::{
    Level, OpenApproval, Place, Record, Rev, Seq, Session, SessionStatus, Workspace, WorkspaceStatus,
};

use super::support::{
    ended, hearing, hold_option_space, live, on_the_keyboard, open_on_a_chat, press_space, ready, say,
};
use crate::support::{Stack, Ui, id, one_chat, open_on_the_chat};

#[gpui_kit::test]
fn opening_settings_ends_dictation_and_drops_what_was_not_final(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.press("secondary-,");
    ui.press("escape");

    assert_eq!(live(&mut ui), None);
    ui.click("dictate");
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("only what's said since", |ui| ui.composer_text() == "In hub.");
}

#[gpui_kit::test]
fn another_chat_ends_dictation_and_nothing_goes_in_either(cx: &mut TestAppContext) {
    let (mut world, first) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_submissions = true;
    let (_fake, mut ui) = open_on_the_chat(cx, world, &first);
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.pick_item("new-tab", "New chat");
    ui.wait("the new chat to show", |ui| ui.active_chat() != first);

    assert_eq!(live(&mut ui), None);
    ui.click("dictate");
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("only what's said in this chat", |ui| ui.composer_text() == "In hub.");
    ui.wait_for_every_call();
    assert_eq!(ui.view().records().session(&first).unwrap().draft.text, "");
    ui.show_chat(&first);
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn a_question_taking_the_composers_place_ends_dictation(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_submissions = true;
    let (following, asked) = (world.following.clone(), world.asked.clone());
    let session = world.sessions.iter().find(|s| s.id == chat).unwrap().clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the chat to be followed", |_| following.any(|l| matches!(l, Level::Session { id } if id == &chat)));
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    let mut asked_event = SessionEvent {
        session_id: chat.clone(),
        ts_ms: NOW_MS,
        place: Place::new(1),
        ..event(
            Seq::new(1),
            approval_request("approval-1", asking(vec![question("Red or blue?", &["Red", "Blue"], false)])).into(),
        )
    };
    following.send_event(&chat, &asked_event);
    ui.view().feed().unwrap().take_record(Record::Session(Session {
        status: SessionStatus::WaitingApproval,
        last_seq: asked_event.seq,
        open_approvals: vec![OpenApproval { seq: asked_event.seq, approval_id: "approval-1".into() }],
        rev: Rev::new(10),
        ..session.clone()
    }));
    ui.wait("what it asks to show", |ui| ui.has(id("question")));
    ui.click(id("question-answer-0"));
    ui.click(id("question-send"));
    ui.wait("the answer to be sent", |_| asked.count("session_decide") == 1);
    let resolved = following.send_after(
        &mut asked_event,
        decided("approval-1", Decision::Answer { answers: vec![QuestionAnswer { picked: vec![0], typed: None }] }),
    );
    ui.view().feed().unwrap().take_record(Record::Session(Session {
        status: SessionStatus::Idle,
        last_seq: resolved.seq,
        open_approvals: Vec::new(),
        rev: Rev::new(11),
        ..session
    }));
    ui.wait("the composer to come back", |ui| !ui.has(id("question")) && ui.has("dictate"));

    assert_eq!(live(&mut ui), None, "the composer comes back with nothing being dictated");
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn archiving_the_workspace_ends_dictation_and_another_can_be_dictated_to(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_submissions = true;
    let first = world.workspaces[0].clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.view().feed().unwrap().take_record(Record::Workspace(Workspace {
        status: WorkspaceStatus::Archived,
        archived_at_ms: Some(NOW_MS + 1),
        rev: Rev::new(10),
        ..first.clone()
    }));
    ui.wait("its pane to go", |ui| !ui.view().panes.contains_key(&first.id));

    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    ui.click("new-workspace-create");
    ui.wait_for_a_new_workspace(before);
    ui.click("dictate");
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("what's said in the next workspace", |ui| ui.composer_text() == "In hub.");
}

#[gpui_kit::test]
fn the_hub_restarting_leaves_it_dictating_as_it_leaves_whats_typed(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    ui.new_workspace();
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the");
    hearing(&mut ui, "fix");

    let pid = stack.client().hub_status().unwrap().pid;
    local_hub::stop_hub(&stack.hub.paths).unwrap();
    ui.wait_for_new_hub(&stack, pid);

    assert!(live(&mut ui).is_some_and(|text| text.starts_with("fix")), "still dictating");
    say(&mut ui, &engine, "test");
    ui.click(dictation_ui::STOP);
    ui.wait("all of it, as one sentence", |ui| ui.composer_text() == "Fix the test.");
}

#[gpui_kit::test]
fn losing_the_hub_ends_it_since_the_composer_goes(cx: &mut TestAppContext) {
    let mut stack = Stack::new();
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    // So the app can't start another hub once this one has gone.
    let daemon = stack.without_a_daemon();
    let mut ui = Ui::open(cx, &stack);
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    ui.new_workspace();
    let engine = ready(&mut ui);
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    let pane = ui.pane().unwrap();

    local_hub::stop_hub(&stack.hub.paths).unwrap();
    ui.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    // Ended as the hub went, not as it comes back, so the microphone isn't on for as long as there's no hub.
    assert!(!ui.cx.read_entity(&pane, desktop::workspace_pane::WorkspacePane::dictating));
    local_hub::connect_or_start(&stack.hub.paths, &daemon, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the hub to come back", |ui| matches!(ui.view().linking(), Linking::Ready));

    assert_eq!(live(&mut ui), None, "the composer comes back with nothing being dictated");
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn another_app_in_front_stops_dictating_as_letting_go_does_and_what_was_said_goes_in(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    ui.bring_to_front();
    let engine = ready(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.send_to_back();
    ui.wait("the final text", |ui| ui.composer_text() == "Fix the test.");
    assert!(ui.has("dictate"), "the microphone stays, so what's beside it doesn't move");
    ui.bring_to_front();
    press_space(&mut ui);
    assert_eq!(ui.composer_text(), "Fix the test. ", "Space types again once the app is back");

    // Started from the button, it stops too, even with Space down for the other app, as ⌘Space would be.
    ui.click("dictate");
    say(&mut ui, &engine, "in hub");
    hearing(&mut ui, "in");
    on_the_keyboard(&mut ui, true);
    ui.send_to_back();
    ui.wait("the final text", |ui| ui.composer_text() == "Fix the test. In hub.");
    ended(&mut ui);
}

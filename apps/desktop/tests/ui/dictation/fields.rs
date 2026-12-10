use client_core::fake_hub::events::{first_turn, user_prompt};
use client_core::fake_hub::{Asked, World};
use dictation::fake::FakeEngine;
use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::QuestionAnswer;
use protocol::fixtures::{approval_request, asking, question, to_run};
use protocol::model::{AnswerSoFar, DecisionDraft, SessionId, SessionStatus, SoFar};

use super::support::{
    SCRIPT, ended, hearing, hold_option_space, let_go, live, open_on_a_chat, press_space, ready, ready_with, say,
};
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

fn open_with_a_repo(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Asked) {
    let mut world = World::default();
    world.accept_submissions = true;
    world.repo("signals");
    let asked = world.asked.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the repository", |ui| !ui.view().records().repos().is_empty());
    (fake, ui, asked)
}

fn open_asking(cx: &mut TestAppContext, asks: Asks) -> (FakeHub, Ui<'_>, SessionId, Asked) {
    let events = first_turn(user_prompt("go"), [approval_request("approval-1", asks).into()]);
    let (mut world, chat) = one_chat(SessionStatus::WaitingApproval, events);
    world.accept_submissions = true;
    let asked = world.asked.clone();
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("what it asks to show", |ui| ui.has("question"));
    (fake, ui, chat, asked)
}

fn last_decision(asked: &Asked) -> Option<Decision> {
    let call = asked.last("session_decide")?;
    serde_json::from_value(call.get("decision")?.clone()).ok()
}

fn created_prompt(asked: &Asked) -> Option<String> {
    asked.last("new_workspace_create")?.get("made_of")?.get("text")?.as_str().map(str::to_string)
}

/// `None` with nothing.
fn answer(ui: &Ui) -> Option<Vec<AnswerSoFar>> {
    let draft = ui.cx.read_entity(&ui.transcript().unwrap(), |t, cx| t.question().and_then(|p| p.read(cx).so_far(cx)));
    answers_of(&draft?)
}

fn answers_of(draft: &DecisionDraft) -> Option<Vec<AnswerSoFar>> {
    let SoFar::Answers { answers } = &draft.so_far else { return None };
    Some(answers.clone())
}

#[gpui_kit::test]
fn a_dictated_answer_is_selected_kept_and_sent_with_its_last_words(cx: &mut TestAppContext) {
    let (_fake, mut ui, chat, asked) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], false)]));
    let engine = ready(&mut ui);
    assert!(!ui.has("dictate"), "question answers have no microphone button");
    ui.click("question-other");

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");

    ui.wait("the dictated answer to be selected and kept", |ui| {
        ui.view()
            .records()
            .session(&chat)
            .and_then(|session| session.decision_draft.as_ref())
            .and_then(answers_of)
            .is_some_and(|answers| answers[0].typed == "Fix the test." && answers[0].other)
    });
    hearing(&mut ui, "in");
    ui.press("enter");
    ui.wait("the complete answer", |_| {
        matches!(
            last_decision(&asked),
            Some(Decision::Answer { answers })
                if answers == [QuestionAnswer { picked: Vec::new(), typed: Some("Fix the test. In hub.".into()) }]
        )
    });
}

#[gpui_kit::test]
fn cancelling_an_answer_restores_its_text_without_leaving_the_input(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, _) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], false)]));
    let engine = ready(&mut ui);
    ui.click("question-other");
    ui.input("Keep this");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    ui.wait("the first sentence", |ui| answer(ui).is_some_and(|d| d[0].typed.contains("Fix the test.")));

    ui.press("alt-escape");
    let_go(&mut ui);
    ui.input(" here");

    assert_eq!(answer(&ui).unwrap()[0].typed, "Keep this here");
    assert!(live(&mut ui).is_none());
    assert!(ui.has("question"));
}

#[gpui_kit::test]
fn a_question_change_drops_tentative_words_and_the_next_answer_has_its_own_recording(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, _) = open_asking(
        cx,
        asking(vec![question("First?", &["One", "Two"], false), question("Second?", &["One", "Two"], false)]),
    );
    let engine = ready(&mut ui);
    ui.click("question-other");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    // The recording toolbar replaces the pager; navigation still ends a retained field.
    let panel = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.question().unwrap().clone());
    ui.cx.update_window(ui.handle, |_, window, cx| window.focus(&panel.focus_handle(cx), cx)).unwrap();
    ui.let_what_is_asked_settle();
    ui.press("right");
    let_go(&mut ui);
    assert!(live(&mut ui).is_none());
    ui.click("question-other");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "in hub");
    let_go(&mut ui);

    ui.wait("the second answer", |ui| answer(ui).is_some_and(|d| d[1].typed == "In hub."));
    let draft = answer(&ui).unwrap();
    assert!(draft[0].typed.is_empty());
    assert_eq!(draft[1].typed, "In hub.");
}

#[gpui_kit::test]
fn creating_waits_for_the_final_dictated_prompt(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked) = open_with_a_repo(cx);
    let engine = ready(&mut ui);
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    // Its middle is spare writing room below the input's current lines, and still takes typing and dictation.
    ui.click("new-workspace-writing");
    ui.input("say:");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    ui.wait("the first sentence", |ui| ui.dialog_text() == "say: Fix the test.");
    hearing(&mut ui, "in");

    assert!(!ui.has("new-workspace-create"));
    ui.press("enter");

    ui.wait_for_a_new_workspace(before);
    assert_eq!(created_prompt(&asked).as_deref(), Some("say: Fix the test. In hub."));
    assert!(!ui.has_dialog());
}

#[gpui_kit::test]
fn escape_cancels_first_then_closes_and_reopening_has_no_old_recording(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_with_a_repo(cx);
    let engine = ready(&mut ui);
    ui.open_new_workspace();
    ui.input("Keep this");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    ui.wait("the first sentence", |ui| ui.dialog_text().contains("Fix the test."));

    ui.press("alt-escape");
    let_go(&mut ui);
    assert!(ui.has_dialog());
    assert_eq!(ui.dialog_text(), "Keep this");
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    ui.open_new_workspace();

    assert!(live(&mut ui).is_none());
    assert_eq!(ui.dialog_text(), "Keep this");
    ui.press("shift-tab");
    assert!(ui.dialog_planning(), "adding dictation preserves the prompt's other shortcuts");
}

#[gpui_kit::test]
fn a_transcription_failure_keeps_the_dialog_and_its_text_without_creating(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_with_a_repo(cx);
    let engine = ready_with(&mut ui, FakeEngine::new(SCRIPT).failing());
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    ui.input("Keep this");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.press("enter");

    ui.wait("the transcription error", |ui| {
        ui.view().error.as_deref().is_some_and(|e| e.starts_with("Dictation stopped:"))
    });
    ended(&mut ui);
    assert!(ui.has_dialog());
    assert_eq!(ui.view().records().workspaces().len(), before);
    assert_eq!(ui.dialog_text(), "Keep this");
}

#[gpui_kit::test]
fn holding_space_in_a_multiple_answer_keeps_its_choices_and_enter_finishes_live_words(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, asked) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], true)]));
    let engine = ready(&mut ui);
    ui.click("question-answer-0");
    ui.click("question-other");
    press_space(&mut ui);
    ui.cx.executor().advance_clock(dictation_ui::SPACE_DICTATES_AFTER);
    ui.frame();
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    assert!(!ui.has("question-send"));
    ui.press("enter");

    ui.wait("both the choice and the complete dictated answer", |_| {
        matches!(
            last_decision(&asked),
            Some(Decision::Answer { answers })
                if answers == [QuestionAnswer { picked: vec![0], typed: Some("Fix the test.".into()) }]
        )
    });
}

#[gpui_kit::test]
fn enter_can_finish_the_first_sentence_before_any_answer_is_final(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, asked) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], false)]));
    let engine = ready(&mut ui);
    ui.click("question-other");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    assert!(answer(&ui).is_none(), "no final text has selected an answer yet");
    assert!(!ui.has("question-send"));
    ui.press("enter");
    ui.wait("the first sentence to be sent", |_| {
        matches!(
            last_decision(&asked),
            Some(Decision::Answer { answers })
                if answers == [QuestionAnswer { picked: Vec::new(), typed: Some("Fix the test.".into()) }]
        )
    });
}

#[gpui_kit::test]
fn starting_in_the_dialog_releases_the_composers_recording(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    ui.input("Keep this");
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    ui.open_new_workspace();
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "in hub");
    let_go(&mut ui);
    ui.wait("the dialog's own words", |ui| ui.dialog_text() == "In hub.");
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    assert_eq!(ui.composer_text(), "Keep this");
    assert!(live(&mut ui).is_none());
}

#[gpui_kit::test]
fn dictating_feedback_never_turns_an_empty_denial_into_allow(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, asked) = open_asking(cx, to_run(r#"rm -rf "$(cat gone-path)""#));
    let engine = ready(&mut ui);
    ui.click("question-answer-0");
    ui.click("question-other");
    hold_option_space(&mut ui);
    ui.press("enter");
    ended(&mut ui);
    ui.wait_for_every_call();
    assert_eq!(asked.count("session_decide"), 0, "the empty denial sent nothing");

    ui.click("question-other");
    let_go(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    ui.press("enter");
    ui.wait("the dictated denial", |_| {
        matches!(last_decision(&asked), Some(Decision::Deny { words, .. }) if words.as_deref() == Some("Fix the test."))
    });
}

#[gpui_kit::test]
fn the_dialog_keeps_its_keys_when_the_microphone_offer_is_hidden(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_with_a_repo(cx);
    ui.open_new_workspace();
    ui.click("dictate");
    ui.click("dictation-hide");
    super::support::type_keys(&mut ui, "a", "a");
    assert_eq!(ui.dialog_text(), "a");
    assert!(!ui.has("dictation-hide"));
    assert!(ui.has_dialog());
}

#[gpui_kit::test]
fn the_dialog_keeps_its_keys_when_the_model_is_ready_and_the_button_can_dictate(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = open_with_a_repo(cx);
    ui.open_new_workspace();
    ui.click("dictate");
    let engine = ready(&mut ui);
    super::support::type_keys(&mut ui, "a", "a");
    assert_eq!(ui.dialog_text(), "a");
    ui.click("dictate");
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    ui.press("escape");
    assert_eq!(ui.dialog_text(), "a");
    assert!(live(&mut ui).is_none());
    assert!(ui.has_dialog());
}

#[gpui_kit::test]
fn an_empty_recording_still_allows_a_workspace_without_a_first_prompt(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked) = open_with_a_repo(cx);
    ready(&mut ui);
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    hold_option_space(&mut ui);
    assert!(!ui.has("new-workspace-create"));
    ui.press("enter");
    ui.wait_for_a_new_workspace(before);
    assert!(!ui.has_dialog());
    assert_eq!(created_prompt(&asked).as_deref(), Some(""));
}

use dictation::fake::FakeEngine;
use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::QuestionAnswer;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::fixtures::{asking, question, to_run};
use protocol::model::{AnswerSoFar, ChatId, DecisionDraft, SoFar};
use test_hub::{Asked, TestHub, Turn};

use super::support::{
    SCRIPT, ended, hearing, hold_option_space, let_go, live, open_on_a_chat, open_with_a_repo, press_space, ready,
    ready_with, say,
};
use crate::support::{Ui, one_chat, open_on_the_chat};

fn open_asking(cx: &mut TestAppContext, asks: Asks) -> (TestHub, Ui<'_>, ChatId, Asked) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    crate::support::ask_in_chat(&hub, &chat, [asks]);
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("what it asks to show", |ui| ui.has("question"));
    (hub, ui, chat, asked)
}

fn last_decision(asked: &Asked) -> Option<Decision> {
    Some(asked.answered_approval()?.decision)
}

fn answered(asked: &Asked) -> Option<Vec<QuestionAnswer>> {
    let Decision::Answer { answers } = last_decision(asked)? else { return None };
    Some(answers)
}

fn created_prompt(asked: &Asked) -> Option<String> {
    Some(asked.last_input::<(NewWorkspaceCreate,)>("Workspaces.create")?.0.made_of.text)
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
fn a_link_in_an_answer_edits_as_one_and_sends_as_an_address(cx: &mut TestAppContext) {
    let (_hub, mut ui, chat, asked) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], false)]));
    ui.click("question-other");
    let text = format!("See {}", protocol::link::Link::Chat(chat));
    ui.paste_text(&text);
    ui.wait("the chat link", |ui| ui.has(("prompt-link", 4usize)));
    ui.press("backspace");
    assert_eq!(answer(&ui).unwrap()[0].typed, "See ");
    ui.press("secondary-z");
    ui.press("enter");
    ui.wait("the answer with its address", |_| {
        answered(&asked).is_some_and(|answers| answers[0].typed.as_ref() == Some(&text))
    });
}

#[gpui_kit::test]
fn a_dictated_answer_is_selected_kept_and_sent_with_its_last_words(cx: &mut TestAppContext) {
    let (hub, mut ui, chat, asked) = open_asking(cx, asking(vec![question("What next?", &["One", "Two"], false)]));
    let engine = ready(&mut ui);
    assert!(!ui.has("dictate"), "question answers have no microphone button");
    ui.click("question-other");

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");

    let client = hub.connect("test").unwrap();
    let approval = hub.open_approvals(&chat).remove(0);
    ui.wait("the dictated answer to be selected and kept", |_| {
        test_hub::decision_draft(&client, &chat, &approval)
            .draft
            .as_ref()
            .and_then(answers_of)
            .is_some_and(|answers| answers[0].typed == "Fix the test." && answers[0].other)
    });
    hearing(&mut ui, "in");
    ui.press("enter");
    ui.wait("the complete answer", |_| {
        answered(&asked).as_deref()
            == Some(&[QuestionAnswer { picked: Vec::new(), typed: Some("Fix the test. In hub.".into()) }])
    });
}

#[gpui_kit::test]
fn dictating_on_a_chat_card_keeps_the_answer_separate_from_the_composer(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, vec![crate::chat_questions::ask("branch")]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let engine = ready(&mut ui);
    ui.wait("the question", |ui| ui.visible("write"));
    ui.click("write");

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test. / in hub");
    hearing(&mut ui, "in");
    ui.press("secondary-enter");
    assert_eq!(hub.asked().count("chat_question_answer"), 0);
    let_go(&mut ui);

    ui.wait("the complete answer to reach the hub", |_| {
        hub.asked()
            .last("chat_question_draft")
            .is_some_and(|draft| draft["answers"][0]["typed"] == "Fix the test. In hub.")
    });
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn the_last_live_words_stay_visible_below_a_multiline_answer(cx: &mut TestAppContext) {
    let choices = ["Sidebar", "Home", "Tabs", "Header", "Search", "Files", "Queue"];
    let (_hub, mut ui, _, _) = open_asking(cx, asking(vec![question("Where?", &choices, true)]));
    let script =
        "and keep the branch name readable even when the sidebar is narrow and several workspaces have pull requests";
    let engine = ready_with(&mut ui, FakeEngine::new(&script.split_whitespace().collect::<Vec<_>>()));
    ui.click("question-other");
    ui.input("Only for open pull requests.\nUse the same colours.\nKeep the title visible.\n");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, script);
    ui.wait("the live answer to wrap", |ui| live(ui).is_some_and(|s| s.contains("workspaces")));
    let words = ui.bounds(dictation_ui::LIVE_LINE);
    let list = ui.bounds("question-options");
    assert!(words.size.height > ui.bounds("question-text").size.height, "the live words should wrap");
    assert!(words.bottom() <= list.bottom(), "live words {words:?} extend below the list {list:?}");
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
    assert!(ui.has("new-workspace-writing"));
    assert_eq!(ui.dialog_text(), "Keep this");
    ui.press("escape");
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
        ui.view().latest_error().is_some_and(|e| e.starts_with("Dictation stopped:"))
    });
    ended(&mut ui);
    assert!(ui.has("new-workspace-writing"));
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
        answered(&asked).as_deref() == Some(&[QuestionAnswer { picked: vec![0], typed: Some("Fix the test.".into()) }])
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
        answered(&asked).as_deref()
            == Some(&[QuestionAnswer { picked: Vec::new(), typed: Some("Fix the test.".into()) }])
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
    ui.wait_for_commands();
    assert_eq!(asked.count("ChatControls.answer_approval"), 0, "the empty denial sent nothing");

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
    assert!(ui.has("new-workspace-writing"));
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
    assert!(ui.has("new-workspace-writing"));
}

#[gpui_kit::test]
fn an_empty_recording_requires_explicit_empty_creation(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked) = open_with_a_repo(cx);
    ready(&mut ui);
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    hold_option_space(&mut ui);
    assert!(!ui.has("new-workspace-create"));
    assert!(!ui.has("new-workspace-empty"));
    ui.press("enter");
    assert_eq!(ui.view().records().workspaces().len(), before);
    let_go(&mut ui);
    ui.wait("the explicit empty action", |ui| ui.has("new-workspace-empty"));
    ui.click("new-workspace-empty");
    ui.wait_for_a_new_workspace(before);
    assert_eq!(created_prompt(&asked).as_deref(), Some(""));
}

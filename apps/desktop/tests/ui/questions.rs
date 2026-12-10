#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::event::EventBody;
use protocol::model::SessionStatus;

use crate::support::{Stack, Ui, id};
use crate::tools::in_a_new_workspace;

const ASKED: &str = "Asked";
const ASKED_TWO: &str = "Asked 2 questions";

#[gpui_kit::test]
fn a_question_is_answered_by_choosing_or_typing_and_several_are_asked_one_at_a_time(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);

    ui.ask("ask:Red or blue?=Red/Blue");
    assert!(!ui.has(id("add")), "the composer is put away");
    ui.click(id("question-answer-0"));
    ui.click(id("question-answer-1"));
    ui.click(id("question-send"));
    ui.wait("the answer", |ui| ui.told_to_agent().contains(r#""Red or blue?"=Blue"#));
    ui.wait_for_the_turn();
    assert!(ui.has(id("add")), "the composer is back");

    ui.ask("ask:Which day?=Monday/Tuesday");
    ui.click(id("question-other"));
    ui.input("Friday, if that works");
    ui.press("enter");
    ui.wait("the typed answer", |ui| ui.told_to_agent().contains(r#""Which day?"=Friday, if that works"#));
    ui.wait_for_the_turn();
    ui.input("say:back");
    assert_eq!(ui.composer_text(), "say:back");
    let prompts = ui.events().iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count();
    assert_eq!(prompts, 2, "the answer wasn't sent as a prompt too");
    ui.press("enter");
    ui.wait_idle_with("the reply", |text| text.contains("back"));

    several_questions_are_asked_one_at_a_time(&mut ui);
}

fn several_questions_are_asked_one_at_a_time(ui: &mut Ui<'_>) {
    ui.ask("ask:*Which colors?=Red/Green/Blue|How many?=One/Two|Why?=Because");
    // Only the first question has a third option.
    let showing_the_first = |ui: &mut Ui| ui.has(id("question-answer-2"));

    assert!(ui.off(id("question-send")), "nothing's chosen yet, so the arrow sends nothing");

    ui.click(id("question-answer-0"));
    ui.click(id("question-answer-2"));
    assert!(showing_the_first(ui));

    ui.press("enter");
    assert!(!showing_the_first(ui));
    ui.click(id("question-answer-1"));
    // The third has only one option.
    assert!(!ui.has(id("question-answer-1")), "went on to the third");
    ui.click(id("question-back"));
    assert!(ui.has(id("question-answer-1")) && !showing_the_first(ui), "back to the second");
    ui.click(id("question-dot-0"));
    assert!(showing_the_first(ui));

    ui.click(id("question-send"));
    ui.wait("the answers to the several", |ui| ui.told_to_agent().contains(r#""How many?"=Two"#));
    let told = ui.told_to_agent();
    assert!(told.contains(r#""Which colors?"=Red, Blue"#), "{told}");
    assert!(!told.contains("Why?"), "{told}");
}

#[gpui_kit::test]
fn a_question_answered_or_skipped_stays_as_a_line_that_opens_to_what_was_answered(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);

    ui.ask("ask:Red or blue?=Red/Blue|Why?=Because");
    assert!(ui.labelled(ASKED_TWO).is_empty(), "not in the transcript while it waits");

    // The turn's end can reach the app before the record that closes the question, so each waits for its line.
    ui.click(id("question-answer-1"));
    ui.click(id("question-send"));
    ui.wait("the answered question's line", |ui| ui.labelled(ASKED_TWO).len() == 1);
    ui.wait_for_the_turn();
    ui.ask("ask:Now or later?=Now/Later");
    ui.click(id("question-skip"));
    ui.wait("the skip", |ui| ui.told_to_agent().contains("chose not to answer"));
    ui.wait("the skipped question's line", |ui| ui.labelled(ASKED).len() == 1);
    ui.wait_for_the_turn();
    ui.paste_text("say:a new message");
    ui.press("enter");
    ui.wait_idle_with("the reply", |text| text.contains("a new message"));
    assert_eq!(ui.labelled(ASKED_TWO).len(), 1, "the first still has its own line");
    assert!(ui.shown("asked/").is_empty(), "each starts closed");

    ui.click_labelled(ASKED_TWO, 0);
    assert_eq!(ui.shown("asked/").len(), 1);
    assert_eq!(ui.shown("answer-0/").len(), 1, "what was answered to the first");
    assert_eq!(ui.shown("not-answered-1/").len(), 1, "and that nobody answered the second");
    ui.click_labelled(ASKED, 0);
    assert_eq!(ui.shown("not-answered-0/").len(), 1, "the one that was skipped");
}

#[gpui_kit::test]
fn the_keys_answer_once_what_is_asked_settles_and_closing_settings_gives_it_the_focus(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = in_a_new_workspace(cx, &stack);
    // Asked after a reply that makes the chat a few screens long, for Page Up to scroll.
    ui.ask("prose:20:1;ask:*Which colors?=Red/Green/Blue|How many?=One/Two");
    ui.let_what_is_asked_settle();
    let showing_the_first = |ui: &mut Ui| ui.has(id("question-answer-2"));
    let scrolled = |ui: &Ui| ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.list().scrolled());

    let end = scrolled(&ui);
    ui.press("pageup");
    let up = scrolled(&ui);
    ui.press("pagedown");
    assert!(up < end, "Page Up scrolled the chat up, to {up:?} from {end:?}");
    assert_eq!(scrolled(&ui), end, "and Page Down back down");

    ui.press("right");
    assert!(!showing_the_first(&mut ui));
    ui.press("left");
    assert!(showing_the_first(&mut ui));

    ui.press("0");
    ui.press("pageup");
    assert!(scrolled(&ui) < end, "Page Up scrolled the chat up from the typing row");
    ui.input("Teal");
    ui.click(id("question-other-check"));

    ui.press("escape");
    ui.press("1");
    ui.press("right");
    ui.press("2");
    ui.press("enter");
    ui.wait("the answers by the arrows and numbers", |ui| ui.told_to_agent().contains(r#""How many?"=Two"#));
    let told = ui.told_to_agent();
    assert!(told.contains(r#""Which colors?"=Red"#) && !told.contains("Teal"), "{told}");
    ui.wait_for_the_turn();

    // It takes focus from the composer, and keys that come straight away are taken as typing meant for the composer.
    // Once it settles, a number chooses and Enter sends.
    ui.ask("ask:Tea or coffee?=Tea/Coffee");
    ui.press("1");
    ui.press("enter");
    ui.let_what_is_asked_settle();
    ui.press("2");
    ui.press("enter");
    ui.wait("the answer by keys", |ui| ui.told_to_agent().contains(r#""Tea or coffee?"=Coffee"#));
    assert!(!ui.told_to_agent().contains("=Tea"), "keys before it settled chose nothing");
    ui.wait_for_the_turn();

    closing_settings_gives_focus_to_a_question_that_came_meanwhile(&mut ui, &stack);
}

fn closing_settings_gives_focus_to_a_question_that_came_meanwhile(ui: &mut Ui<'_>, stack: &Stack) {
    let chat = ui.active_chat();
    ui.click("composer");

    ui.press("secondary-,");
    stack.client().session_prompt(&chat, "ask:Now or later?=Now/Later", None).unwrap();
    ui.wait("the question", |ui| ui.session_status() == Some(SessionStatus::WaitingApproval));
    ui.next_open_approval();
    ui.press("escape");
    ui.wait("the question to show", |ui| ui.has(id("question")));

    ui.let_what_is_asked_settle();
    ui.press("2");
    ui.press("enter");
    ui.wait("the answer by keys, after Settings", |ui| ui.told_to_agent().contains(r#""Now or later?"=Later"#));
}

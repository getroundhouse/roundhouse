#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::approvals::{Asks, Decision, Request};
use protocol::capability::asking::{Question, by_text};
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use protocol::fixtures::question;
use protocol::model::{ApprovalId, SessionStatus, ToolUseId};
use test_hub::events::{denied, said, typed_call};
use test_hub::{AgentTurn, TestHub};

use crate::support::{Ui, id, scripted_workspace};

const ASKED: &str = "Asked";
const ASKED_TWO: &str = "Asked 2 questions";

fn open_scripted(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let (hub, ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
    });
    (hub, ui)
}

async fn ask_in_turn(turn: &mut AgentTurn, questions: Vec<Question>) {
    let tool_use_id = ToolUseId::from(turn.next_id("toolu"));
    let approval_id = ApprovalId::from(turn.next_id("req"));
    let request = Request {
        asks: Asks::Questions { questions: questions.clone() },
        suggested: Vec::new(),
        always: false,
        why: None,
    };
    turn.event(typed_call(&turn.next_id("msg"), tool_use_id.as_str(), Call::Questions));
    let decision = turn.ask_approval(approval_id, Some(tool_use_id.clone()), None, request).await;
    let result = match decision {
        Some(Decision::Answer { answers }) => {
            let answered = by_text(&questions, &answers);
            if answered.is_empty() {
                denied(tool_use_id.as_str(), "The user chose not to answer.", None)
            } else {
                let pairs: Vec<_> = answered.iter().map(|(q, a)| format!("\"{q}\"={a}")).collect();
                said(tool_use_id.as_str(), &format!("Your questions have been answered: {}.", pairs.join(", ")))
            }
        }
        _ => denied(tool_use_id.as_str(), "denied", None),
    };
    turn.event(result);
}

fn queue_questions(hub: &TestHub, questions: Vec<Question>) {
    hub.queue_turn(move |mut turn| {
        let questions = questions.clone();
        async move {
            ask_in_turn(&mut turn, questions).await;
        }
    });
}

#[gpui_kit::test]
fn a_question_is_answered_by_choosing_or_typing_and_several_are_asked_one_at_a_time(cx: &mut TestAppContext) {
    let (hub, mut ui) = open_scripted(cx);

    queue_questions(&hub, vec![question("Red or blue?", &["Red", "Blue"], false)]);
    ui.ask("ask:Red or blue?");
    assert!(!ui.has(id("add")), "the composer is put away");
    ui.click(id("question-answer-0"));
    ui.click(id("question-answer-1"));
    ui.click(id("question-send"));
    ui.wait("the answer", |ui| ui.told_to_agent().contains(r#""Red or blue?"=Blue"#));
    ui.wait_for_the_turn();
    assert!(ui.has(id("add")), "the composer is back");

    queue_questions(&hub, vec![question("Which day?", &["Monday", "Tuesday"], false)]);
    ui.ask("ask:Which day?");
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

    several_questions_are_asked_one_at_a_time(&hub, &mut ui);
}

fn several_questions_are_asked_one_at_a_time(hub: &TestHub, ui: &mut Ui<'_>) {
    queue_questions(
        hub,
        vec![
            question("Which colors?", &["Red", "Green", "Blue"], true),
            question("How many?", &["One", "Two"], false),
            question("Why?", &["Because"], false),
        ],
    );
    ui.ask("ask:several");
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
    let (hub, mut ui) = open_scripted(cx);

    queue_questions(
        &hub,
        vec![question("Red or blue?", &["Red", "Blue"], false), question("Why?", &["Because"], false)],
    );
    ui.ask("ask:two");
    assert!(ui.labelled(ASKED_TWO).is_empty(), "not in the transcript while it waits");

    // The turn's end can reach the app before the record that closes the question, so each waits for its line.
    ui.click(id("question-answer-1"));
    ui.click(id("question-send"));
    ui.wait("the answered question's line", |ui| ui.labelled(ASKED_TWO).len() == 1);
    ui.wait_for_the_turn();
    queue_questions(&hub, vec![question("Now or later?", &["Now", "Later"], false)]);
    ui.ask("ask:one");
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
    let (hub, mut ui) = open_scripted(cx);
    // Asked after a reply that makes the chat a few screens long, for Page Up to scroll.
    let long_prose = (0..20)
        .map(|i| format!("Paragraph {i}: {}", "signal box keeps the ledger of every train that passes. ".repeat(4)))
        .collect::<Vec<_>>()
        .join("\n\n");
    let first_questions =
        vec![question("Which colors?", &["Red", "Green", "Blue"], true), question("How many?", &["One", "Two"], false)];
    hub.queue_turn(move |mut turn| {
        let prose = long_prose.clone();
        let questions = first_questions.clone();
        async move {
            turn.say(prose);
            ask_in_turn(&mut turn, questions).await;
        }
    });
    ui.ask("prose and ask");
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
    queue_questions(&hub, vec![question("Tea or coffee?", &["Tea", "Coffee"], false)]);
    ui.ask("ask:Tea or coffee?");
    ui.press("1");
    ui.press("enter");
    ui.let_what_is_asked_settle();
    ui.press("2");
    ui.press("enter");
    ui.wait("the answer by keys", |ui| ui.told_to_agent().contains(r#""Tea or coffee?"=Coffee"#));
    assert!(!ui.told_to_agent().contains("=Tea"), "keys before it settled chose nothing");
    ui.wait_for_the_turn();

    closing_settings_gives_focus_to_a_question_that_came_meanwhile(&mut ui, &hub);
}

fn closing_settings_gives_focus_to_a_question_that_came_meanwhile(ui: &mut Ui<'_>, hub: &TestHub) {
    let chat = ui.active_chat();
    let client = hub.connect("test").unwrap();
    ui.click("composer");

    ui.press("secondary-,");
    queue_questions(hub, vec![question("Now or later?", &["Now", "Later"], false)]);
    client.session_prompt(&chat, "ask:Now or later?", None).unwrap();
    ui.wait("the question", |ui| ui.session_status() == Some(SessionStatus::WaitingApproval));
    ui.next_open_approval();
    ui.press("escape");
    ui.wait("the question to show", |ui| ui.has(id("question")));

    ui.let_what_is_asked_settle();
    ui.press("2");
    ui.press("enter");
    ui.wait("the answer by keys, after Settings", |ui| ui.told_to_agent().contains(r#""Now or later?"=Later"#));
}

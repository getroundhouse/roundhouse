#![cfg(test)]

use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::capability::asking::TypedAnswer;
use protocol::event::EventBody;
use protocol::fixtures::events::text;
use protocol::fixtures::question;
use protocol::model::{ApprovalId, ChatQuestion, QuestionReply};
use protocol::prompt::PromptFrom;
use test_hub::Turn;

use crate::support::{Ui, one_chat, open_on_the_chat};

pub(crate) fn ask(key: &str) -> EventBody {
    let q = ChatQuestion {
        question: question("Which branch?", &["Main", "Release"], false),
        context: Some("Choose a base.".into()),
    };
    EventBody::QuestionAsked { question_id: key.into(), questions: vec![q], reply: None, withdrawn: None }
}

/// Those in the chat's log, in the order they were sent.
fn answers(ui: &Ui) -> Vec<(ApprovalId, QuestionReply)> {
    let reply = |event: protocol::event::ChatEvent| match event.body {
        EventBody::UserPrompt { from: PromptFrom::QuestionReply { question_id, reply, .. }, .. } => {
            Some((question_id, *reply))
        }
        _ => None,
    };
    ui.events().into_iter().filter_map(reply).collect()
}

#[gpui_kit::test]
fn cmd_enter_sends_only_the_focused_card_and_leaves_the_composer_draft_alone(cx: &mut TestAppContext) {
    let fixed = |text| {
        let mut question = question(text, &["Yes", "No"], false);
        question.typed = TypedAnswer::No;
        ChatQuestion { question, context: None }
    };
    let checks = EventBody::QuestionAsked {
        question_id: "checks".into(),
        questions: vec![fixed("Run tests?"), fixed("Check formatting?")],
        reply: None,
        withdrawn: None,
    };
    let (hub, chat) = one_chat(Turn::Idle, vec![checks, ask("branch")]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the question with a write button", |ui| ui.visible("write"));
    ui.input("Keep this draft.");
    ui.press("right");
    assert!(ui.off("back"));

    let no = ui.labelled("No")[0].bounds().center();
    ui.click_at(no);
    assert!(ui.off("next"));
    ui.press("right");
    assert!(ui.off("next"));
    ui.press("left");
    assert!(ui.off("back"));
    ui.press("right");
    assert!(ui.off("next"));
    ui.click("back");

    ui.click("write");
    ui.press("secondary-enter");
    ui.input("Main");
    ui.press("right");
    assert!(ui.off("back"));
    ui.press("enter");
    ui.input("After tests.");
    ui.press_at_once(&["secondary-enter", "secondary-enter"]);

    ui.wait("one answer and the other card", |ui| answers(ui).len() == 1 && ui.labelled("Release").is_empty());
    let (question_id, reply) = answers(&ui).pop().unwrap();
    assert_eq!(question_id.as_str(), "branch");
    assert_eq!(reply.answers[0].typed.as_deref(), Some("Main\nAfter tests."));

    ui.click(("choice", 0usize));
    ui.press("secondary-enter");
    ui.wait("the choices to be sent", |ui| answers(ui).len() == 2 && !ui.visible("skip"));
    let (_, reply) = answers(&ui).into_iter().find(|(question_id, _)| question_id.as_str() == "checks").unwrap();
    assert_eq!(reply.answers[0].picked, [0]);
    assert!(reply.answers[1].is_empty());
    assert_eq!(hub.asked().count("chat_question_answer"), 2);
    assert_eq!(ui.composer_text(), "Keep this draft.");
    ui.press("escape");
    ui.input(" More.");
    assert_eq!(ui.composer_text(), "Keep this draft. More.");
}

#[gpui_kit::test]
fn an_answer_shows_on_its_question_and_leaves_the_composer_alone(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, vec![ask("branch")]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the open card", |ui| ui.visible("skip"));
    ui.input("Keep this in the composer.");
    ui.click(("choice", 1usize));
    ui.click("write");
    ui.input("After tests.");
    ui.wait("a shared draft", |_| hub.asked().count("chat_question_draft") > 0);
    ui.click("answer");
    ui.wait("the answer to be sent", |ui| answers(ui).len() == 1 && !ui.visible("skip"));
    let (question_id, reply) = answers(&ui).pop().unwrap();
    assert_eq!(question_id.as_str(), "branch");
    assert_eq!(reply.by, None);
    assert_eq!(reply.answers[0].picked, [1]);
    assert_eq!(reply.answers[0].typed.as_deref(), Some("After tests."));
    let row = "call/event/1/0";
    assert_eq!(ui.label(row).as_deref(), Some("Which branch? You chose “Release” · You wrote “After tests.”"));
    ui.click(row);
    ui.wait("the answer opened", |ui| ui.visible("asked/event/1/0"));
    assert_eq!(ui.label(row).as_deref(), Some("Question answered"));
    let copied = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.all_as_copied());
    assert_eq!(copied, "Which branch?\n\nChoose a base.\n\nRelease\n\nAfter tests.");
    ui.click(row);
    ui.wait("the question closed", |ui| !ui.has("asked/event/1/0"));
    assert_eq!(ui.composer_text(), "Keep this in the composer.");
}

#[gpui_kit::test]
fn page_down_scrolls_the_chat_after_a_focused_answer_leaves_the_screen(cx: &mut TestAppContext) {
    let events = vec![text("before", &"Checking.\n\n".repeat(120)), ask("branch")];
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("write");
    ui.input("Use main.");

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(5000.0))));
    assert!(!ui.visible("skip"));
    let transcript = ui.transcript().unwrap();
    let before = ui.cx.read_entity(&transcript, |t, _| t.list().scrolled());
    ui.press("pagedown");
    assert!(ui.cx.read_entity(&transcript, |t, _| t.list().scrolled()) > before);
}

#[gpui_kit::test]
fn review_leaves_space_above_a_question_on_an_earlier_page(cx: &mut TestAppContext) {
    let mut events = vec![text("before", "I found two branches."), ask("branch")];
    events.extend((0..650).map(|i| text(&format!("m-{i}"), "Still checking.")));
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the shortcut above the composer", |ui| ui.visible("questions") && !ui.visible("skip"));

    ui.click("questions");
    ui.wait("the controls on the earlier page", |ui| ui.visible("skip") && !ui.visible("questions"));

    let gap = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
        let list = t.list();
        list.row_height(0).unwrap() - list.scrolled()
    });
    assert_eq!(gap, look::Space::Small.size());

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), -gap)));
    assert!(!ui.visible("questions"), "the whole card still fits at the top edge");
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(-1.0))));
    assert!(ui.visible("questions"), "Review returns as soon as the top is clipped");
    assert!(ui.visible("skip"));
    ui.click("questions");
    ui.wait("the whole card back in view", |ui| ui.visible("skip") && !ui.visible("questions"));
}

#[gpui_kit::test]
fn review_stays_hidden_through_a_tall_question_until_either_end_moves_into_the_chat(cx: &mut TestAppContext) {
    let mut card = ask("branch");
    let EventBody::QuestionAsked { questions, .. } = &mut card else { unreachable!() };
    questions[0].context = Some("A change to review.\n".repeat(60));
    let events = vec![text("before", "I found two branches."), card, text("after", &"Still checking.\n\n".repeat(50))];
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("Review for the earlier question", |ui| ui.visible("questions") && !ui.visible("skip"));

    ui.click("questions");
    assert!(!ui.visible("questions"), "the jump leaves the usual gap above the card");
    let scroll = |ui: &mut Ui<'_>, by| ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), by)));
    scroll(&mut ui, px(1.0));
    assert!(ui.visible("questions"), "the top moved down past the gap");
    ui.click("questions");
    let (to_end, height) = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
        let list = t.list();
        let card = list.row_height(1).unwrap() - look::Space::Large.size();
        let height = list.viewport().size.height;
        (look::Space::Small.size() + card - height, height)
    });
    assert!(to_end > px(0.0));
    scroll(&mut ui, -to_end);
    assert!(!ui.visible("questions"), "the bottom of the card still reaches the bottom of the chat");
    scroll(&mut ui, px(-1.0));
    assert!(ui.visible("questions"), "the bottom of the card has started to scroll away");
    assert!(ui.bounds("transcript").size.height < height);
    assert!(ui.visible("questions"), "the shortcut stays put after it takes space from the chat");
    scroll(&mut ui, px(1.0));
    assert!(!ui.visible("questions"), "the card fills the chat again");
}

#[gpui_kit::test]
fn a_question_and_a_blocked_goal_can_both_be_reviewed(cx: &mut TestAppContext) {
    let (mut events, mut goal) = spec_screens::goal_chats::goal_to_review();
    events.insert(0, ask("branch"));
    events.insert(1, text("between", &"Looking at the sidebar.\n\n".repeat(40)));
    goal.blocked_at = spec_screens::goal_chats::blocked_at(&events);
    let (hub, chat) = crate::goals::codex_with(events);
    hub.observe(protocol::fixtures::observed::goal(chat.clone(), Some(goal)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("both reminders", |ui| ui.visible("questions") && ui.visible("review-goal"));
    ui.click("questions");
    ui.wait("the question, with the goal still below", |ui| ui.visible("skip") && ui.visible("review-goal"));
    ui.click("review-goal");
    ui.wait("the goal, with the question still above", |ui| ui.visible("goal-card") && ui.visible("questions"));
}

#[gpui_kit::test]
fn a_dropped_answer_brings_back_review_and_the_original_choices_and_note(cx: &mut TestAppContext) {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::model::{Place, QuestionReply, Seq};
    use protocol::prompt::Prompt;

    let mut events = vec![ask("branch")];
    events.extend((0..650).map(|i| text(&format!("m-{i}"), "Still checking.")));
    let reply = QuestionReply {
        by: None,
        answers: vec![QuestionAnswer { picked: vec![1], typed: Some("After tests.".into()) }],
    };
    let from = PromptFrom::QuestionReply {
        question_id: "branch".into(),
        asked: Seq::FIRST,
        asked_at: Place::new(1),
        reply: Box::new(reply.clone()),
    };
    events.push(EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Release"), from });
    events.push(EventBody::PromptDropped { prompt: Seq::new(652) });
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the reminder at the bottom", |ui| ui.visible("questions") && !ui.visible("skip"));
    ui.click("questions");
    ui.wait("the answer ready to send again", |ui| {
        ui.visible("answer") && ui.on("answer") && ui.visible("answer-dropped/event/1/0")
    });
    ui.click("answer");
    ui.wait("the answer to be sent again", |ui| answers(ui).len() == 2 && !ui.visible("skip"));
    assert_eq!(answers(&ui).pop().unwrap().1, reply);
    assert!(!ui.visible("questions"));
}

#[gpui_kit::test]
fn a_withdrawn_card_opens_to_the_questions_and_one_reason(cx: &mut TestAppContext) {
    let mut card = ask("branch");
    let EventBody::QuestionAsked { questions, .. } = &mut card else { unreachable!() };
    questions.push(ChatQuestion { question: question("Which tag?", &[], false), context: None });
    let withdrawal = EventBody::QuestionWithdrawn {
        question_id: "branch".into(),
        asked: protocol::model::Seq::FIRST,
        why: "I found the release checklist.".into(),
    };
    let (hub, chat) = one_chat(Turn::Idle, vec![card, withdrawal]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let row = "call/event/1/0";
    ui.wait("the withdrawn card", |ui| ui.visible(row));
    assert_eq!(ui.label(row).as_deref(), Some("Which branch? +1 more · Withdrawn"));
    assert!(!ui.visible("skip") && !ui.visible("questions"));
    ui.click(row);
    ui.wait("the reason", |ui| ui.visible("asked/event/1/0"));
    assert_eq!(ui.label(row).as_deref(), Some("2 questions withdrawn"));
    let copied = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.all_as_copied());
    assert_eq!(copied, "Which branch?\n\nChoose a base.\n\nWhich tag?\n\nI found the release checklist.");
}

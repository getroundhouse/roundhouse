#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::turns::Goal;
use protocol::capability::{Capabilities, Claimed};
use protocol::client::chat_controls::GoalChange;
use protocol::fixtures::observed;
use protocol::model::{ChatId, RunCapabilities, RunId};
use spec_screens::goal_chats;
use test_hub::{TestHub, Turn};

use crate::support::{Phone, a_workspace};

const CHANGE_GOAL: &str = "ChatControls.change_goal";

fn open_chat<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> (Phone<'a>, ChatId, Goal) {
    with_history(cx, hub, Vec::new())
}

fn with_history<'a>(
    cx: &'a mut TestAppContext,
    hub: &TestHub,
    mut events: Vec<protocol::event::EventBody>,
) -> (Phone<'a>, ChatId, Goal) {
    let workspace = a_workspace(hub);
    let (more, mut goal) = goal_chats::goal_to_review();
    events.extend(more);
    goal.blocked_at = goal_chats::blocked_at(&events);
    let chat = hub.chat(&workspace.id, Turn::Idle, events);
    let mut claims = Capabilities::default();
    claims.turns.goals = Some(Claimed {});
    hub.set_agent(&chat, |s| s.capabilities = Some(RunCapabilities::new(RunId::new(1), claims)));
    let mut phone = Phone::open_on(cx, hub);
    phone.open_chat(&workspace);
    (phone, chat, goal)
}

#[gpui_kit::test]
fn clear_works_above_the_composer_without_jumping(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (mut phone, chat, goal) = open_chat(cx, &hub);
    let asked = hub.asked();
    let target = goal.target();
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    phone.wait("the card is out of view", |p| p.has("review-goal") && p.has("clear-goal"));
    phone.tap("clear-goal");
    phone.wait("clear", |_| asked.count(CHANGE_GOAL) == 1);
    hub.complete_control(&chat);
    assert_eq!(asked.last_input(CHANGE_GOAL), Some((chat.clone(), GoalChange::Clear { target })));
    assert!(phone.has("review-goal"));
    hub.observe(observed::goal(chat, None));
    phone.wait("the controls go away", |p| !p.has("review-goal") && !p.has("clear-goal"));
}

#[gpui_kit::test]
fn a_blocked_goal_can_be_reviewed_and_resumed(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (mut phone, chat, mut goal) = open_chat(cx, &hub);
    let asked = hub.asked();
    let blocked_at = goal.blocked_at.take();
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    phone.wait("blocked without a known reply", |p| p.has("open-goal") && p.has("resume-goal") && p.has("clear-goal"));
    assert!(!phone.has("review-goal") && !phone.has("goal-card") && !phone.has("goal"));
    phone.tap("open-goal");
    phone.wait("read the goal here", |p| p.has("goal-card") && p.has("open-goal"));
    phone.tap("open-goal");

    goal.blocked_at = blocked_at;
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    phone.wait("jump and act above the composer", |p| {
        p.has("review-goal") && p.has("clear-goal") && p.has("resume-goal")
    });
    assert!(!phone.has("open-goal") && !phone.has("goal"));
    phone.tap("review-goal");
    phone.wait("back at the card", |p| p.has("goal-card") && !p.has("review-goal") && !p.has("goal"));
    assert_eq!(asked.count(CHANGE_GOAL), 0);
    phone.tap("resume-goal");
    phone.wait("resume", |_| asked.count(CHANGE_GOAL) == 1);
    hub.complete_control(&chat);
    assert_eq!(asked.last_input(CHANGE_GOAL), Some((chat.clone(), GoalChange::Resume { target: goal.target() })));
    hub.observe(observed::goal(chat.clone(), Some(goal_chats::goal())));
    phone.wait("running", |p| p.has("pause-goal") && !p.has("goal-card"));
}

#[gpui_kit::test]
fn the_completed_goal_is_still_in_the_transcript_without_a_live_goal(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let (events, _) = goal_chats::met_goal();
    hub.chat(&workspace.id, Turn::Idle, events);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the goal summary", |p| p.has("goal-met/event/4/0"));
    assert!(!phone.has("goal") && !phone.has("dismiss-goal") && !phone.has("review-goal"));
    assert_eq!(hub.asked().count(CHANGE_GOAL), 0);
}

#[gpui_kit::test]
fn a_past_block_opens_in_place_without_goal_controls(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, Turn::Idle, goal_chats::resolved_goal());
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the recorded stop", |p| p.has("call/event/4/0"));
    phone.tap("call/event/4/0");
    phone.wait("original goal and usage", |p| p.has("goal-blocked/event/4/0"));
    assert!(!phone.has("resume-goal") && !phone.has("clear-goal"));
    phone.tap("call/event/4/0");
    phone.wait("closed", |p| !p.has("goal-blocked/event/4/0"));
    assert_eq!(hub.asked().count(CHANGE_GOAL), 0);
}

#[gpui_kit::test]
fn a_question_and_a_blocked_goal_share_one_reminder_on_the_phone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let history = spec_screens::question_chats::in_chat();
    let (mut phone, chat, goal) = with_history(cx, &hub, history);
    hub.observe(observed::goal(chat, Some(goal)));
    phone.wait("questions in front", |p| p.has("questions") && p.has("switch-reminders") && !p.has("review-goal"));
    phone.tap("switch-reminders");
    phone.wait("only the goal controls", |p| !p.has("questions") && p.has("review-goal") && p.has("resume-goal"));
    phone.tap("switch-reminders");
    phone.wait("back to questions", |p| p.has("questions") && !p.has("resume-goal"));
    phone.tap("questions");
    phone.wait("the question in the chat", |p| p.has("skip") && !p.has("questions"));
}

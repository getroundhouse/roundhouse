#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::turns::Goal;
use protocol::capability::{Capabilities, Claimed};
use protocol::fixtures::observed;
use protocol::model::{RunCapabilities, RunId, SessionId, SessionStatus};
use spec_screens::chats;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

fn open_chat<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> (Phone<'a>, SessionId, Goal) {
    let workspace = a_workspace(hub);
    let (events, goal) = chats::goal_to_review();
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, events);
    let mut claims = Capabilities::default();
    claims.turns.goals = Some(Claimed {});
    hub.update_session(&chat, |s| s.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), claims)));
    let mut phone = Phone::open_on(cx, hub);
    phone.open_chat(&workspace);
    (phone, chat, goal)
}

#[gpui_kit::test]
fn clear_works_above_the_composer_without_jumping(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (mut phone, chat, goal) = open_chat(cx, &hub);
    let asked = hub.asked();
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    phone.wait("the card is out of view", |p| p.has("review-goal") && p.has("clear-goal"));
    phone.tap("clear-goal");
    phone.wait("clear", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "clear");
    assert!(phone.has("review-goal"));
    hub.observe(observed::goal(chat, None));
    phone.wait("the controls go away", |p| !p.has("review-goal") && !p.has("clear-goal"));
}

#[gpui_kit::test]
fn a_blocked_goal_can_be_reviewed_and_resumed(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (mut phone, chat, mut goal) = open_chat(cx, &hub);
    let asked = hub.asked();
    let reply = goal.reply.take();
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    phone.wait("blocked without a known reply", |p| p.has("open-goal") && p.has("resume-goal") && p.has("clear-goal"));
    assert!(!phone.has("review-goal") && !phone.has("goal-card") && !phone.has("goal"));
    phone.tap("open-goal");
    phone.wait("read the goal here", |p| p.has("goal-card") && p.has("open-goal"));
    phone.tap("open-goal");

    goal.reply = reply;
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    phone.wait("jump and act above the composer", |p| {
        p.has("review-goal") && p.has("clear-goal") && p.has("resume-goal")
    });
    assert!(!phone.has("open-goal") && !phone.has("goal"));
    phone.tap("review-goal");
    phone.wait("back at the card", |p| p.has("goal-card") && !p.has("review-goal") && !p.has("goal"));
    assert_eq!(asked.count("session_goal"), 0);
    phone.tap("resume-goal");
    phone.wait("resume", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "resume");
    hub.observe(observed::goal(chat.clone(), Some(chats::goal())));
    phone.wait("running", |p| p.has("pause-goal") && !p.has("goal-card"));
}

#[gpui_kit::test]
fn the_completed_goal_is_still_in_the_transcript_without_a_live_goal(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let (events, _) = chats::met_goal();
    hub.chat(&workspace.id, SessionStatus::Idle, events);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the goal summary", |p| p.has("goal-met/event/4/0"));
    assert!(!phone.has("goal") && !phone.has("dismiss-goal") && !phone.has("review-goal"));
    assert_eq!(hub.asked().count("session_goal"), 0);
}

#[gpui_kit::test]
fn a_past_block_opens_in_place_without_goal_controls(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, chats::resolved_goal());
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the recorded stop", |p| p.has("call/event/4/0"));
    phone.tap("call/event/4/0");
    phone.wait("original goal and usage", |p| p.has("goal-blocked/event/4/0"));
    assert!(!phone.has("resume-goal") && !phone.has("clear-goal"));
    phone.tap("call/event/4/0");
    phone.wait("closed", |p| !p.has("goal-blocked/event/4/0"));
    assert_eq!(hub.asked().count("session_goal"), 0);
}

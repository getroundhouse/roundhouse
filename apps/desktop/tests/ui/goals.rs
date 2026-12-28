#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::turns::GoalStatus;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::fixtures::observed;
use protocol::model::{AgentKind, RunCapabilities, RunId, SessionId, SessionStatus};
use spec_screens::{chats, goal_chats};
use test_hub::TestHub;

use crate::support::{one_chat, open_on_the_chat};

fn codex() -> (TestHub, SessionId) {
    codex_with(chats::finished())
}

pub(super) fn codex_with(events: Vec<protocol::event::EventBody>) -> (TestHub, SessionId) {
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let agent = agents::descriptions().into_iter().find(|a| a.kind == AgentKind::Codex).unwrap();
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Codex;
        session.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), agent.capabilities));
    });
    (hub, chat)
}

#[gpui_kit::test]
fn sending_a_goal_leaves_the_budget_to_codex(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    ui.wait("the goal draft", |ui| ui.visible("goal"));
    assert!(!ui.has("add-budget"));
    ui.press("enter");
    ui.wait("the goal to be accepted", |ui| ui.composer_text().is_empty());
    let request = asked.last("session_goal").unwrap();
    assert_eq!(request["change"]["objective"], "Fix the build");
    assert!(request["change"]["budget_tokens"].is_null());
    assert_eq!(asked.count("session_submit"), 0);
}

#[gpui_kit::test]
fn a_refused_goal_keeps_the_draft(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    hub.wire().refuse(|r| matches!(r, ClientRequest::SessionGoal(_)), ApiError::new(ErrorCode::Conflict, "try later"));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    ui.press("enter");
    ui.wait("a reason", |ui| ui.view().error.as_ref().is_some_and(|e| e.contains("try later")));
    assert_eq!(ui.composer_text(), "/goal Fix the build");
    assert!(ui.visible("goal"));
    ui.input(" today");
    ui.press("enter");
    ui.wait("the edited goal was retried", |_| hub.asked().count("session_goal") == 2);
    assert_eq!(hub.asked().last("session_goal").unwrap()["change"]["objective"], "Fix the build today");
}

#[gpui_kit::test]
fn the_goal_and_steps_open_independently_and_the_agent_reports_the_result(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    let show = |status| {
        let mut goal = goal_chats::goal();
        goal.status = status;
        hub.observe(observed::goal(chat.clone(), Some(goal)));
    };
    show(GoalStatus::Active);
    hub.say_todos(&chat, chats::steps_active());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("goal and steps", |ui| ui.visible("pause-goal") && ui.visible("steps-toggle"));
    ui.input("/goal");
    ui.press("enter");
    ui.wait("the goal details", |ui| ui.visible("clear-goal") && ui.composer_text().is_empty());
    assert_eq!(asked.count("session_goal"), 0);
    ui.click("steps-toggle");
    ui.wait("both open", |ui| ui.visible("steps-rows") && ui.visible("clear-goal"));
    ui.click("pause-goal");
    ui.wait("pause", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "pause");
    show(GoalStatus::Paused);
    ui.wait("resume", |ui| ui.on("resume-goal"));
    ui.click("resume-goal");
    ui.wait("resume asked", |_| asked.count("session_goal") == 2);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "resume");
    show(GoalStatus::Met);
    assert_eq!(asked.count("session_goal"), 2);
    ui.wait("only steps", |ui| !ui.has("goal") && ui.visible("steps-rows"));
}

#[gpui_kit::test]
fn the_current_run_can_lack_goals_even_if_its_agent_usually_has_them(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    hub.update_session(&chat, |session| {
        session.agent_capabilities.as_mut().unwrap().claims.turns.goals = None;
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    assert_eq!(ui.composer_text(), "/goal Fix the build");
    assert!(!ui.has("goal"));
}

#[gpui_kit::test]
fn a_higher_budget_allows_resume_only_once_the_agent_has_reported_it(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    let mut goal = goal_chats::goal();
    goal.status = GoalStatus::OverBudget;
    goal.used_tokens = 20_125;
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("goal details", |ui| ui.visible("clear-goal"));
    assert!(!ui.has("budget"));
    assert!(!ui.has("resume-goal"));

    goal.budget_tokens = Some(30_000);
    hub.observe(observed::goal(chat, Some(goal)));
    ui.wait("resume", |ui| ui.visible("resume-goal") && ui.on("resume-goal"));
    assert_eq!(asked.count("session_goal"), 0);
}

#[gpui_kit::test]
fn trying_to_queue_a_goal_keeps_it_in_the_composer_until_sent_directly(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    hub.update_session(&chat, |session| session.status = SessionStatus::Running);
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    ui.press("secondary-enter");
    ui.wait("the goal needs to be sent directly", |ui| {
        ui.view().error.as_ref().is_some_and(|e| e.contains("Send the goal directly"))
    });
    assert_eq!(ui.composer_text(), "/goal Fix the build");
    assert_eq!(asked.count("session_submit"), 0);
    assert_eq!(asked.count("session_goal"), 0);
    ui.press("enter");
    ui.wait("the goal was sent", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.count("session_submit"), 0);
}

#[gpui_kit::test]
fn an_unsupported_goal_is_neither_retried_nor_sent_as_text(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    hub.wire().refuse(|r| matches!(r, ClientRequest::SessionGoal(_)), ApiError::new(ErrorCode::Unsupported, "unknown"));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    ui.wait("goal offered", |ui| ui.has("goal"));
    ui.press("enter");
    ui.wait("unavailable", |ui| !ui.has("goal") && ui.view().error.is_some());
    ui.press("enter");
    assert_eq!(ui.composer_text(), "/goal Fix the build");
    assert_eq!(asked.count("session_submit"), 0);
    assert_eq!(asked.count("session_goal"), 1);
}

#[gpui_kit::test]
fn editing_a_prompt_into_a_goal_leaves_the_queue_editor_open(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    hub.update_session(&chat, |s| {
        s.status = SessionStatus::Running;
        s.queued = vec![protocol::model::QueuedPrompt {
            intent: None,
            client_msg_id: "later".into(),
            prompt: protocol::prompt::Prompt::new("Original"),
            from: protocol::prompt::PromptFrom::Person,
            compaction: None,
        }];
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("queued prompt", |ui| ui.visible("queued-later"));
    ui.hover("queued-later");
    ui.click("edit-queued-later");
    ui.press("secondary-a");
    ui.paste_text("/goal Fix the build");
    ui.press("enter");
    let asked = hub.asked();
    ui.wait("the queue refuses a goal", |ui| {
        ui.view().error.as_ref().is_some_and(|e| e.contains("Only prompts can be queued"))
    });
    assert_eq!(asked.count("session_change_queued"), 0);
    assert_eq!(crate::queue::queued(&ui)[0].prompt.text, "Original");
    ui.press("secondary-a");
    ui.paste_text("Edited");
    ui.press("enter");
    ui.wait("the same editor can save a prompt", |_| asked.last("session_change_queued").is_some());
    assert_eq!(asked.last("session_change_queued").unwrap()["text"], "Edited");
}

#[gpui_kit::test]
fn review_returns_to_the_blocked_reply_and_resume_brings_back_the_running_goal(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px};
    use protocol::fixtures::events::text;
    let (mut events, mut goal) = goal_chats::blocked_goal();
    events.insert(events.len() - 3, text("earlier", &"Checking the sidebar.\n\n".repeat(60)));
    goal.blocked_at = goal_chats::blocked_at(&events);
    let (hub, chat) = codex_with(events);
    let asked = hub.asked();
    let show = |goal: &protocol::capability::turns::Goal| hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    show(&goal);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the card under the reply", |ui| ui.visible("goal-card") && ui.on("resume-goal"));
    assert!(!ui.has("goal") && !ui.has("review-goal"));

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(1200.0))));
    ui.wait("controls pointing down to the card", |ui| ui.visible("review-goal") && !ui.visible("goal-card"));
    assert!(ui.on("clear-goal") && ui.on("resume-goal"));
    assert_eq!(ui.label("review-goal").as_deref(), Some("Jump to goal card"));
    ui.input("Keep this draft.");
    ui.click("review-goal");
    ui.wait("the card again", |ui| ui.visible("goal-card") && !ui.has("review-goal"));
    assert_eq!(ui.composer_text(), "Keep this draft.");
    assert_eq!(asked.count("session_goal"), 0);
    ui.click("resume-goal");
    ui.wait("resume", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "resume");
    let mut last = ui.events().pop().unwrap();
    let resolution = protocol::capability::turns::GoalResolution {
        action: protocol::capability::turns::GoalAction::Resumed,
        wait_ms: Some(240_000),
    };
    let blocked = protocol::model::Seq::new(5);
    hub.following().send_after(&mut last, protocol::event::EventBody::GoalResolved { blocked, resolution });
    goal.status = GoalStatus::Active;
    goal.blocked_at = None;
    show(&goal);
    ui.wait("the running goal and the earlier stop", |ui| {
        ui.visible("pause-goal") && !ui.has("goal-card") && ui.visible("call/event/5/0")
    });
    ui.click("call/event/5/0");
    ui.wait("read the old objective", |ui| ui.visible("goal-blocked/event/5/0"));
    ui.click("call/event/5/0");
    ui.wait("close the line", |ui| !ui.has("goal-blocked/event/5/0"));
    assert_eq!(asked.count("session_goal"), 1);
}

#[gpui_kit::test]
fn a_completed_goal_stays_in_the_transcript_as_the_next_one_starts_and_finishes(cx: &mut TestAppContext) {
    use protocol::event::EventBody;
    use protocol::fixtures::events::{replied, text};
    let (events, mut goal) = goal_chats::met_goal();
    let (hub, chat) = codex_with(events);
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let first = "goal-met/event/4/0";
    ui.wait("the first summary", |ui| ui.visible(first));
    assert!(!ui.has("goal") && !ui.has("dismiss-goal") && !ui.has("clear-goal") && !ui.has("review-goal"));
    ui.input("/goal Fix the build");
    ui.press("enter");
    ui.wait("a fresh goal", |ui| asked.count("session_goal") == 1 && ui.composer_text().is_empty());
    let request = asked.last("session_goal").unwrap();
    assert_eq!(request["change"]["action"], "start");
    assert_eq!(request["change"]["objective"], "Fix the build");
    goal.objective = "Fix the build".into();
    goal.status = GoalStatus::Active;
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    ui.wait("the running goal and previous summary", |ui| ui.visible("pause-goal") && ui.visible(first));

    let mut last = ui.events().pop().unwrap();
    let following = hub.following();
    following.send_after(&mut last, text("verified", "The build passes."));
    goal.status = GoalStatus::Met;
    let met = following.send_after(&mut last, EventBody::GoalMet((&goal).into()));
    following.send_after(&mut last, replied("The build passes.", 8, 0.02));
    hub.observe(observed::goal(chat, None));
    let second = format!("goal-met/event/{}/0", met.seq);
    ui.wait("both summaries without a current goal", |ui| {
        ui.visible(first) && ui.visible(second.clone()) && !ui.has("goal")
    });
    assert_eq!(asked.count("session_goal"), 1);
    crate::finding::find(&mut ui, "without covering");
    crate::finding::settle_with_the_match_in_view(&mut ui);
}

#[gpui_kit::test]
fn slash_goal_opens_the_card_here_until_the_chat_has_a_place_for_it(cx: &mut TestAppContext) {
    let (_, mut goal) = goal_chats::blocked_goal();
    goal.blocked_at = None;
    let (hub, chat) = codex_with(Vec::new());
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the goal is blocked", |ui| ui.on("open-goal"));
    ui.input("/goal");
    ui.press("enter");
    ui.wait("the card above the composer", |ui| ui.visible("goal-card") && ui.on("open-goal"));
    assert!(!ui.has("review-goal"));
}

#[gpui_kit::test]
fn slash_goal_finds_a_blocked_goal_above_the_latest_exchange(cx: &mut TestAppContext) {
    let (events, goal) = goal_chats::goal_to_review();
    let (hub, chat) = codex_with(events);
    let asked = hub.asked();
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the older reply needs help", |ui| ui.visible("review-goal"));
    ui.input("/goal");
    ui.press("enter");
    ui.wait("clear on the blocked card", |ui| ui.visible("goal-card") && ui.on("clear-goal"));
    ui.click("clear-goal");
    ui.wait("clear", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "clear");
    hub.observe(observed::goal(chat, None));
    ui.wait("the card is gone", |ui| !ui.has("goal-card") && !ui.has("goal") && !ui.has("review-goal"));
    assert!(ui.assistant_text().contains("The badge fits"));
}

#[gpui_kit::test]
fn finding_the_old_goal_opens_its_line_after_the_chat_is_reopened(cx: &mut TestAppContext) {
    let (hub, chat) = codex_with(goal_chats::resolved_goal());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the earlier stop", |ui| ui.visible("call/event/4/0"));
    assert!(!ui.has("goal-blocked/event/4/0") && !ui.has("resume-goal") && !ui.has("clear-goal"));
    crate::finding::find(&mut ui, "without covering");
    crate::finding::settle_with_the_match_in_view(&mut ui);
    assert!(ui.visible("goal-blocked/event/4/0"));
    assert_eq!(hub.asked().count("session_goal"), 0);
}

#[gpui_kit::test]
fn resume_and_clear_work_beside_the_draft_without_jumping_to_the_card(cx: &mut TestAppContext) {
    for action in ["resume", "clear"] {
        let (events, goal) = goal_chats::goal_to_review();
        let (hub, chat) = codex_with(events);
        let asked = hub.asked();
        hub.observe(observed::goal(chat.clone(), Some(goal)));
        let mut ui = open_on_the_chat(cx, &hub, &chat);
        ui.wait("the card is above the latest reply", |ui| ui.visible("review-goal"));
        ui.input("Shorten the branch name.");
        let button = if action == "resume" { "resume-goal" } else { "clear-goal" };
        ui.click(button);
        ui.wait("change the goal", |_| asked.count("session_goal") == 1);
        assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], action);
        assert!(ui.visible("review-goal") && !ui.visible("goal-card"));
        let resumed = (action == "resume").then(goal_chats::goal);
        hub.observe(observed::goal(chat, resumed));
        ui.wait("the compact row goes away", |ui| !ui.has("review-goal") && !ui.has("resume-goal"));
        assert_eq!(ui.has("pause-goal"), action == "resume");
        assert_eq!(ui.composer_text(), "Shorten the branch name.");
        assert_eq!(asked.count("session_goal"), 1);
        assert_eq!(asked.count("session_submit"), 0);
    }
}

#[gpui_kit::test]
fn a_reply_cannot_move_the_controls_during_a_press_or_while_reading_the_goal(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent};
    let (events, mut goal) = goal_chats::goal_to_review();
    let (hub, chat) = codex_with(events);
    let blocked_at = goal.blocked_at.take();
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("compact controls before the reply", |ui| {
        ui.on("open-goal") && ui.on("clear-goal") && ui.on("resume-goal")
    });
    assert!(!ui.has("review-goal") && !ui.has("goal-card") && !ui.has("goal"));
    let position = ui.bounds("open-goal").center();
    ui.send(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() });
    goal.blocked_at = blocked_at;
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    ui.wait("the reply is known", |ui| {
        let view = ui.view();
        let records = view.records();
        records.session(&chat).and_then(|s| records.goal(s)).is_some_and(|goal| goal.blocked_at.is_some())
    });
    assert!(ui.visible("open-goal") && !ui.has("review-goal"));
    ui.send(MouseUpEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() });
    ui.wait("the full card above the composer", |ui| ui.visible("goal-card") && ui.visible("open-goal"));
    assert!(!ui.has("review-goal"));
    ui.click("open-goal");
    ui.wait("after closing, jump to the reply", |ui| ui.visible("review-goal") && !ui.has("open-goal"));
    assert_eq!(hub.asked().count("session_goal"), 0);
}

#[gpui_kit::test]
fn a_partly_visible_card_keeps_its_actions_in_reach(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px};
    use protocol::fixtures::events::text;
    let (mut events, mut goal) = goal_chats::blocked_goal();
    events.insert(events.len() - 3, text("earlier", &"Checking the sidebar.\n\n".repeat(60)));
    goal.blocked_at = goal_chats::blocked_at(&events);
    let (hub, chat) = codex_with(events);
    hub.observe(observed::goal(chat.clone(), Some(goal)));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the whole card", |ui| ui.visible("goal-card") && ui.on("clear-goal"));
    let edge = ui.bounds("transcript").bottom();
    let card = ui.bounds("goal-card");
    let by = edge - card.top() - card.size.height * 0.7;
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), by)));
    ui.wait("the card crosses the edge", |ui| ui.bounds("goal-card").bottom() > edge);
    assert!(!ui.has("review-goal"));
    for action in ["clear-goal", "resume-goal"] {
        assert!(ui.bounds(action).bottom() <= edge);
    }
    ui.click("clear-goal");
    ui.wait("clear from the pinned buttons", |_| hub.asked().count("session_goal") == 1);
    assert_eq!(hub.asked().last("session_goal").unwrap()["change"]["action"], "clear");
}

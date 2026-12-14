#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::turns::GoalStatus;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::fixtures::observed;
use protocol::model::{AgentKind, RunCapabilities, RunId, SessionId, SessionStatus};
use spec_screens::chats;
use test_hub::TestHub;

use crate::support::{one_chat, open_on_the_chat};

fn codex() -> (TestHub, SessionId) {
    let (hub, chat) = one_chat(SessionStatus::Idle, chats::finished());
    let agent = agents::descriptions().into_iter().find(|a| a.kind == AgentKind::Codex).unwrap();
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Codex;
        session.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), agent.capabilities));
    });
    (hub, chat)
}

#[gpui_kit::test]
fn the_goal_and_its_budget_go_together_without_a_prompt(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("/goal Fix the build");
    ui.wait("the draft", |ui| ui.visible("add-budget"));
    ui.click("add-budget");
    ui.input("20000");
    ui.click("save-budget");
    ui.wait("the applied budget", |ui| ui.visible("edit-budget"));
    ui.press("enter");
    ui.wait("the goal to be accepted", |ui| ui.composer_text().is_empty());
    let request = asked.last("session_goal").unwrap();
    assert_eq!(request["change"]["objective"], "Fix the build");
    assert_eq!(request["change"]["budget_tokens"], 20000);
    assert_eq!(asked.count("session_send"), 0);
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
    ui.wait("the budget can be edited again", |ui| ui.visible("add-budget"));
}

#[gpui_kit::test]
fn the_goal_and_steps_open_independently_and_the_agent_reports_the_result(cx: &mut TestAppContext) {
    let (hub, chat) = codex();
    let asked = hub.asked();
    let show = |status| {
        let mut goal = chats::goal();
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
    ui.wait("both open", |ui| ui.visible("steps-rows") && ui.visible("budget"));
    ui.click("pause-goal");
    ui.wait("pause", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "pause");
    show(GoalStatus::Paused);
    ui.wait("resume", |ui| ui.on("resume-goal"));
    ui.click("resume-goal");
    ui.wait("resume asked", |_| asked.count("session_goal") == 2);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "resume");
    show(GoalStatus::Met);
    ui.wait("summary", |ui| ui.on("dismiss-goal"));
    ui.click("dismiss-goal");
    ui.wait("clear", |_| asked.count("session_goal") == 3);
    assert_eq!(asked.last("session_goal").unwrap()["change"]["action"], "clear");
    hub.observe(observed::goal(chat.clone(), None));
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
    let mut goal = chats::goal();
    goal.status = GoalStatus::OverBudget;
    goal.used_tokens = 20_125;
    hub.observe(observed::goal(chat.clone(), Some(goal.clone())));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("raise budget", |ui| ui.visible("budget"));
    assert!(!ui.has("resume-goal"));
    ui.click("budget");
    ui.press("secondary-a");
    ui.input("30000");
    ui.click("save-budget");
    ui.wait("budget sent", |_| asked.count("session_goal") == 1);
    let request = asked.last("session_goal").unwrap();
    assert_eq!(request["change"]["action"], "budget");
    assert_eq!(request["change"]["budget_tokens"], 30000);
    assert!(!ui.has("resume-goal"));
    goal.budget_tokens = Some(30_000);
    hub.observe(observed::goal(chat, Some(goal)));
    ui.wait("resume", |ui| ui.visible("resume-goal") && ui.on("resume-goal"));
    assert_eq!(asked.count("session_goal"), 1);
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
    assert_eq!(asked.count("session_queue"), 0);
    assert_eq!(asked.count("session_goal"), 0);
    ui.press("enter");
    ui.wait("the goal was sent", |_| asked.count("session_goal") == 1);
    assert_eq!(asked.count("session_send"), 0);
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
    assert_eq!(asked.count("session_send"), 0);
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

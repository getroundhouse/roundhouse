#![cfg(test)]

use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::event::EventBody;
use protocol::fixtures::{observed, typed_call, typed_result};
use protocol::model::{QueuedPrompt, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};
use test_hub::events::{command, first_turn, printed, text, user_prompt};

use crate::support::{one_chat, open_on_the_chat};

fn step(text: &str, status: TodoStatus, doing: Option<&str>) -> Todo {
    Todo { id: None, text: text.into(), status, doing: doing.map(Into::into), priority: None, after: Vec::new() }
}

#[gpui_kit::test]
fn steps_tray_toggles_and_hides_todo_tool_calls_from_the_transcript(cx: &mut TestAppContext) {
    let todos = TodoList {
        items: vec![
            step("Inspect wire protocol", TodoStatus::Done, None),
            step("Run tests", TodoStatus::InProgress, Some("Running workspace tests")),
            step("Update docs", TodoStatus::Pending, None),
        ],
        note: Some("Updated after checking tests.".into()),
    };
    let events = first_turn(
        user_prompt("Build the steps tray."),
        [
            // Seq 3: Call::Todos (hidden) + Seq 4: its paired CallResult (hidden).
            EventBody::Assistant {
                subagent: None,
                message_id: Some("m1".into()),
                model: None,
                blocks: vec![typed_call("todo-1", Call::Todos(todos.clone()))],
                first_index: None,
            },
            EventBody::AgentUser {
                subagent: None,
                blocks: vec![typed_result("todo-1", CallOutput::Words { text: "Updated todos".into() }, false)],
            },
            // Seq 5: regular command call (visible) so this test proves the call/event/{seq}/0 ID format.
            command("m2", "cmd-1", "cargo test", Some("Run tests")),
            printed("cmd-1", "ok"),
            text("m3", "Working through the steps now."),
        ],
    );
    let (hub, chat) = one_chat(SessionStatus::Running, events);
    hub.say_todos(&chat, todos);
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the steps tray", |ui| ui.visible("steps") && ui.visible("steps-toggle"));
    assert!(!ui.has("steps-rows"), "collapsed by default");
    assert!(ui.assistant_text().contains("Working through the steps now."));
    assert!(ui.has("call/event/5/0"), "non-todo calls render at call/event/<seq>/0");
    assert!(!ui.has("call/event/3/0"), "Call::Todos is hidden from the rendered transcript");

    ui.click("steps-toggle");
    ui.wait("expanded step rows", |ui| ui.visible("steps-rows") && ui.visible("step-row-0"));
    assert!(ui.visible("step-row-2"));

    ui.click("steps-toggle");
    ui.wait("collapsed again", |ui| !ui.has("steps-rows"));
}

#[gpui_kit::test]
fn opening_a_finished_steps_tray_stays_open_across_record_updates(cx: &mut TestAppContext) {
    let finished = TodoList {
        items: vec![step("First", TodoStatus::Done, None), step("Second", TodoStatus::Cancelled, None)],
        note: None,
    };
    let (hub, chat) = one_chat(SessionStatus::Idle, first_turn(user_prompt("All done."), [text("m1", "Done.")]));
    hub.say_todos(&chat, finished);
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the finished steps tray", |ui| ui.visible("steps") && ui.visible("steps-toggle"));
    assert!(!ui.has("steps-rows"), "collapsed by default");

    ui.click("steps-toggle");
    ui.wait("expanded finished tray", |ui| ui.visible("steps-rows") && ui.visible("step-row-0"));

    // An unrelated record update (typing a draft or re-applying the snapshot) must not collapse it.
    let pane = ui.pane().unwrap();
    let workspace_id = ui.cx.read_entity(&pane, |pane, _| pane.workspace().id.clone());
    let records = ui.view().records().in_workspace(&workspace_id).unwrap();
    ui.cx.update(|cx| pane.update(cx, |pane, cx| pane.set_records(records, cx)));
    ui.frame();
    assert!(ui.visible("steps-rows"), "finished tray stays open after unrelated set_records");
}

#[gpui_kit::test]
fn a_long_step_list_scrolls_without_pushing_the_composer_off_screen(cx: &mut TestAppContext) {
    let items = Vec::from_fn(20, |index| {
        let status = match index.cmp(&5) {
            std::cmp::Ordering::Less => TodoStatus::Done,
            std::cmp::Ordering::Equal => TodoStatus::InProgress,
            std::cmp::Ordering::Greater => TodoStatus::Pending,
        };
        step(&format!("Step number {index}"), status, None)
    });
    let (hub, chat) = crate::goals::codex_with(first_turn(user_prompt("Do twenty steps."), []));
    hub.say_todos(&chat, TodoList { items, note: None });
    hub.observe(observed::goal(chat.clone(), Some(spec_screens::goal_chats::goal())));
    hub.update_session(&chat, |s| {
        s.status = SessionStatus::Running;
        s.queued = vec![QueuedPrompt {
            intent: None,
            client_msg_id: "q1".into(),
            prompt: Prompt::new("Follow-up prompt"),
            from: PromptFrom::Person,
            compaction: None,
        }];
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the goal, steps and queue", |ui| ui.visible("goal") && ui.visible("steps") && ui.visible("queue"));
    let goal = ui.bounds("goal");
    let steps = ui.bounds("steps");
    let queue = ui.bounds("queue");
    assert_eq!(goal.left(), steps.left(), "the goal shares the tray with the steps");
    assert_eq!(steps.left(), queue.left());
    assert!(goal.bottom() <= steps.top() && steps.bottom() <= queue.top());
    assert!(ui.bounds("queue-count").bottom() <= ui.bounds("queue-rows").top(), "the count stays above the list");
    ui.click("steps-toggle");
    ui.wait("expanded rows", |ui| ui.visible("steps-rows") && ui.visible("step-row-0"));

    assert!(ui.visible("stop"), "the composer stays in the window");
    assert!(!ui.visible("step-row-19"), "the list caps its height");
    ui.scroll("step-row-0", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(ui.visible("step-row-19"), "and scrolls to the bottom");
    assert!(ui.visible("stop"));
}

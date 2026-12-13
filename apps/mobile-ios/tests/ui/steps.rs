#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::model::SessionStatus;
use test_hub::TestHub;
use test_hub::events::{first_turn, text, user_prompt};

use crate::support::Phone;

fn step(text: &str, status: TodoStatus, doing: Option<&str>) -> Todo {
    Todo { id: None, text: text.into(), status, doing: doing.map(Into::into), priority: None, after: Vec::new() }
}

#[gpui_kit::test]
fn steps_strip_starts_collapsed_and_toggles_on_tap(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace_id = hub.workspace(&project, "ledger");
    let chat = hub.chat(
        &workspace_id,
        SessionStatus::Running,
        first_turn(user_prompt("Work through the checklist."), [text("m1", "Starting now.")]),
    );
    hub.say_todos(
        &chat,
        TodoList {
            items: vec![
                step("Read the code", TodoStatus::Done, None),
                step("Run tests", TodoStatus::InProgress, Some("Running tests")),
                step("Update docs", TodoStatus::Pending, None),
            ],
            note: None,
        },
    );
    let workspace = hub.workspace_record(&workspace_id);
    let mut phone = Phone::open_on(cx, &hub);

    phone.open_chat(&workspace);
    phone.wait("the steps strip", |phone| phone.has("steps") && phone.has("steps-toggle"));
    assert!(!phone.has("steps-rows"), "collapsed by default");

    phone.tap("steps-toggle");
    phone.wait("expanded steps", |phone| phone.has("steps-rows") && phone.has("step-row-0"));

    phone.tap("steps-toggle");
    phone.wait("collapsed steps", |phone| !phone.has("steps-rows"));
}

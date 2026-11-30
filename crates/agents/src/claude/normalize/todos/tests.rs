use protocol::capability::output::{Todo, TodoList, TodoStatus};
use serde_json::{Value, json};

use super::Todos;

fn call(id: &str, name: &str, input: &Value) -> Value {
    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
}

fn result(id: &str, tool_use_result: &Value) -> Value {
    json!({
        "type": "user",
        "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]},
        "tool_use_result": tool_use_result,
    })
}

#[test]
fn task_create_update_delete_and_status_events_track_the_checklist() {
    let mut todos = Todos::default();

    assert_eq!(
        todos
            .note(&call("c1", "TaskCreate", &json!({"subject": "Write parser", "activeForm": "Writing parser"})), None),
        None
    );
    let created = todos.note(&result("c1", &json!({"task": {"id": "1", "subject": "Write parser"}})), None);
    assert_eq!(
        created,
        Some(TodoList {
            items: vec![Todo {
                id: Some("1".into()),
                text: "Write parser".into(),
                status: TodoStatus::Pending,
                doing: Some("Writing parser".into()),
                priority: None,
                after: Vec::new(),
            }],
            note: None,
        })
    );

    assert_eq!(todos.note(&call("c2", "TaskCreate", &json!({"subject": "Run tests"})), None), None);
    let two = todos.note(&result("c2", &json!({"task": {"id": "2", "subject": "Run tests"}})), None).unwrap();
    assert_eq!(two.items.len(), 2);

    // Claude Code's app-managed status update changes only the named tasks.
    let status_line = json!({
        "type": "system",
        "subtype": "task_list_statuses",
        "statuses": [{"id": "1", "status": "in_progress"}],
    });
    let updated = todos.note(&status_line, None).unwrap();
    assert_eq!(updated.items[0].status, TodoStatus::InProgress);
    assert_eq!(updated.items[1].status, TodoStatus::Pending);

    // TaskUpdate updates status, dependencies, and deletes.
    todos.note(&call("c3", "TaskUpdate", &json!({"taskId": "1", "status": "completed", "addBlockedBy": ["0"]})), None);
    let done = todos
        .note(
            &result(
                "c3",
                &json!({"success": true, "taskId": "1", "updatedFields": ["status", "blockedBy"], "statusChange": {"from": "in_progress", "to": "completed"}}),
            ),
            None,
        )
        .unwrap();
    assert_eq!(done.items[0].status, TodoStatus::Done);
    assert_eq!(done.items[0].after, vec!["0".into()]);

    todos.note(&call("c4", "TaskUpdate", &json!({"taskId": "2", "status": "deleted"})), None);
    let after_delete = todos
        .note(
            &result(
                "c4",
                &json!({"success": true, "taskId": "2", "updatedFields": ["deleted"], "statusChange": {"from": "pending", "to": "deleted"}}),
            ),
            None,
        )
        .unwrap();
    assert_eq!(after_delete.items.len(), 1);
    assert_eq!(after_delete.items[0].id, Some("1".into()));
}

#[test]
fn failed_updates_subagent_calls_and_internal_tasks_are_ignored() {
    let mut todos = Todos::default();

    // Internal metadata tasks are ignored.
    todos.note(&call("i1", "TaskCreate", &json!({"subject": "Hidden", "metadata": {"_internal": true}})), None);
    assert_eq!(todos.note(&result("i1", &json!({"task": {"id": "1", "subject": "Hidden"}})), None), None);

    // Subagent calls are ignored (both by mapped SubagentId and parent_tool_use_id).
    let sub_call = json!({
        "type": "assistant",
        "parent_tool_use_id": "agent-1",
        "message": {"content": [{"type": "tool_use", "id": "s1", "name": "TaskCreate", "input": {"subject": "Sub"}}]}
    });
    let sub_res = json!({
        "type": "user",
        "parent_tool_use_id": "agent-1",
        "message": {"content": [{"type": "tool_result", "tool_use_id": "s1", "content": "ok"}]},
        "tool_use_result": {"task": {"id": "2", "subject": "Sub"}}
    });
    assert_eq!(todos.note(&sub_call, None), None);
    assert_eq!(todos.note(&sub_res, None), None);

    // Create a real task, then fail a TaskUpdate (success: false, e.g. blocked by TaskCompleted hook).
    todos.note(&call("c1", "TaskCreate", &json!({"subject": "Ship"})), None);
    let created = todos.note(&result("c1", &json!({"task": {"id": "3", "subject": "Ship"}})), None).unwrap();
    assert_eq!(created.items.len(), 1);

    todos.note(&call("u1", "TaskUpdate", &json!({"taskId": "3", "status": "completed"})), None);
    assert_eq!(
        todos.note(
            &result("u1", &json!({"success": false, "taskId": "3", "updatedFields": [], "error": "blocked"})),
            None,
        ),
        None
    );
}

#[test]
fn task_list_reconciles_after_resume_and_next_prompt_clears_finished_items() {
    let mut todos = Todos::default();

    // Reconcile from TaskList without prior TaskCreate (e.g. after --resume).
    todos.note(&call("l1", "TaskList", &json!({})), None);
    let listed = todos
        .note(
            &result("l1", &json!({"tasks": [{"id": "1", "subject": "First", "status": "completed", "blockedBy": []}]})),
            None,
        )
        .unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].status, TodoStatus::Done);

    // Starting the next prompt clears finished items so a new task starts a fresh list.
    assert_eq!(todos.note(&json!({"type": "command_lifecycle", "command_uuid": "p2", "state": "started"}), None), None);
    todos.note(&call("c2", "TaskCreate", &json!({"subject": "Next turn"})), None);
    let fresh = todos.note(&result("c2", &json!({"task": {"id": "2", "subject": "Next turn"}})), None).unwrap();
    assert_eq!(fresh.items.len(), 1);
    assert_eq!(fresh.items[0].id, Some("2".into()));
}

#[test]
fn next_prompt_keeps_unfinished_items() {
    let mut todos = Todos::default();
    todos.note(&call("c1", "TaskCreate", &json!({"subject": "Keep going"})), None);
    todos.note(&result("c1", &json!({"task": {"id": "1", "subject": "Keep going"}})), None);

    assert_eq!(todos.note(&json!({"type": "command_lifecycle", "command_uuid": "p2", "state": "started"}), None), None);
    todos.note(&call("c2", "TaskCreate", &json!({"subject": "Second"})), None);
    let two = todos.note(&result("c2", &json!({"task": {"id": "2", "subject": "Second"}})), None).unwrap();
    assert_eq!(two.items.len(), 2);
}

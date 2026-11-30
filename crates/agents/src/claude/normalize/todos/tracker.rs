//! Tracks Claude's task list from confirmed `TaskCreate`, `TaskUpdate`, `TaskList` results and
//! `system/task_list_statuses`.
//!
//! Claude's CLI updates one task at a time and assigns each task's ID only in the tool's result, so
//! pending calls are held until their result confirms what changed. Subagents' own calls are left
//! out so they don't overwrite the parent chat's checklist.

use std::collections::HashMap;

use protocol::capability::output::{Todo, TodoId, TodoList, TodoStatus};
use protocol::model::{SubagentId, ToolUseId};
use serde_json::Value;

use super::super::{id_of, str_of, string_of};

/// What a pending top-level task tool call asked for, held until its `tool_result` confirms it.
#[derive(Debug)]
enum Pending {
    Create {
        subject: Option<String>,
        doing: Option<String>,
        internal: bool,
    },
    Update {
        task_id: Option<TodoId>,
        subject: Option<String>,
        doing: Option<String>,
        status: Option<String>,
        add_blocked_by: Vec<TodoId>,
    },
    List,
}

/// The main agent's task list as the CLI's lines have updated it so far.
#[derive(Debug, Default)]
pub(in super::super) struct Todos {
    items: Vec<Todo>,
    pending: HashMap<ToolUseId, Pending>,
}

impl Todos {
    /// Notes one stdout line and returns the updated checklist whenever the list changed.
    pub(in super::super) fn note(&mut self, value: &Value, by: Option<&SubagentId>) -> Option<TodoList> {
        match str_of(value, "type") {
            Some("command_lifecycle") if str_of(value, "state") == Some("started") => {
                // Match the hub's clear-on-next-prompt and the CLI's own reset of a finished list
                // so a new turn's `TaskCreate` doesn't resurrect finished steps from an earlier turn.
                if self.snapshot().is_finished() {
                    self.items.clear();
                }
                None
            }
            Some("system") if str_of(value, "subtype") == Some("task_list_statuses") => {
                self.apply_statuses(value).then(|| self.snapshot())
            }
            Some("assistant") if !is_subagent(value, by) => {
                self.note_calls(value);
                None
            }
            Some("user") if !is_subagent(value, by) => self.apply_results(value).then(|| self.snapshot()),
            _ => None,
        }
    }

    /// Drops unanswered calls when a turn ends, keeping the confirmed checklist intact.
    pub(in super::super) fn turn_ended(&mut self) {
        self.pending.clear();
    }

    fn snapshot(&self) -> TodoList {
        TodoList { items: self.items.clone(), note: None }
    }

    fn note_calls(&mut self, value: &Value) {
        let blocks = value.get("message").and_then(|message| message.get("content")).and_then(Value::as_array);
        for block in blocks.into_iter().flatten() {
            if str_of(block, "type") != Some("tool_use") {
                continue;
            }
            let (Some(id), Some(name)) = (id_of::<ToolUseId>(block, "id"), str_of(block, "name")) else {
                continue;
            };
            let input = block.get("input").unwrap_or(&Value::Null);
            let pending = match name {
                "TaskCreate" => Pending::Create {
                    subject: string_of(input, "subject"),
                    doing: non_empty(input, "activeForm"),
                    internal: is_internal(input),
                },
                "TaskUpdate" => Pending::Update {
                    task_id: id_of(input, "taskId"),
                    subject: string_of(input, "subject"),
                    doing: non_empty(input, "activeForm"),
                    status: string_of(input, "status"),
                    add_blocked_by: todo_ids_of(input, "addBlockedBy"),
                },
                "TaskList" => Pending::List,
                _ => continue,
            };
            self.pending.insert(id, pending);
        }
    }

    fn apply_results(&mut self, value: &Value) -> bool {
        let blocks = value.get("message").and_then(|message| message.get("content")).and_then(Value::as_array);
        let result = value.get("tool_use_result");
        let mut changed = false;
        for block in blocks.into_iter().flatten() {
            if str_of(block, "type") != Some("tool_result") {
                continue;
            }
            let Some(id) = id_of::<ToolUseId>(block, "tool_use_id") else {
                continue;
            };
            let Some(pending) = self.pending.remove(&id) else {
                continue;
            };
            if block.get("is_error").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(result) = result else {
                continue;
            };
            changed |= match pending {
                Pending::Create { subject, doing, internal } => self.apply_create(result, subject, doing, internal),
                Pending::Update { task_id, subject, doing, status, add_blocked_by } => {
                    self.apply_update(result, task_id, subject, doing, status.as_deref(), add_blocked_by)
                }
                Pending::List => self.apply_list(result),
            };
        }
        changed
    }

    fn apply_create(
        &mut self,
        result: &Value,
        fallback_subject: Option<String>,
        doing: Option<String>,
        internal: bool,
    ) -> bool {
        if internal {
            return false;
        }
        let Some(task) = result.get("task") else {
            return false;
        };
        let Some(id) = id_of::<TodoId>(task, "id") else {
            return false;
        };
        let Some(text) = string_of(task, "subject").or(fallback_subject) else {
            return false;
        };
        let created =
            Todo { id: Some(id.clone()), text, status: TodoStatus::Pending, doing, priority: None, after: Vec::new() };
        if let Some(existing) = self.items.iter_mut().find(|item| item.id.as_ref() == Some(&id)) {
            if *existing == created {
                return false;
            }
            *existing = created;
            return true;
        }
        self.items.push(created);
        true
    }

    fn apply_update(
        &mut self,
        result: &Value,
        fallback_id: Option<TodoId>,
        subject: Option<String>,
        doing: Option<String>,
        fallback_status: Option<&str>,
        add_blocked_by: Vec<TodoId>,
    ) -> bool {
        if result.get("success").and_then(Value::as_bool) != Some(true) {
            return false;
        }
        let Some(task_id) = id_of::<TodoId>(result, "taskId").or(fallback_id) else {
            return false;
        };
        let status_from_result = result.get("statusChange").and_then(|change| str_of(change, "to"));
        let next_status = status_from_result.or(fallback_status);
        let deleted = next_status == Some("deleted")
            || result
                .get("updatedFields")
                .and_then(Value::as_array)
                .is_some_and(|fields| fields.iter().any(|field| field.as_str() == Some("deleted")));
        if deleted {
            let before = self.items.len();
            self.items.retain(|item| item.id.as_ref() != Some(&task_id));
            return self.items.len() != before;
        }
        let Some(item) = self.items.iter_mut().find(|item| item.id.as_ref() == Some(&task_id)) else {
            return false;
        };
        let before = item.clone();
        if let Some(text) = subject {
            item.text = text;
        }
        if let Some(doing) = doing {
            item.doing = Some(doing);
        }
        if let Some(status) = next_status {
            item.status = parse_status(status);
        }
        for dep in add_blocked_by {
            if !item.after.contains(&dep) {
                item.after.push(dep);
            }
        }
        *item != before
    }

    fn apply_list(&mut self, result: &Value) -> bool {
        let Some(tasks) = result.get("tasks").and_then(Value::as_array) else {
            return false;
        };
        let previous: HashMap<&str, Option<&str>> =
            self.items.iter().filter_map(|item| Some((item.id.as_ref()?.as_str(), item.doing.as_deref()))).collect();
        let mut rebuilt = Vec::with_capacity(tasks.len());
        for task in tasks {
            let (Some(id), Some(text), Some(status)) =
                (id_of::<TodoId>(task, "id"), string_of(task, "subject"), str_of(task, "status"))
            else {
                continue;
            };
            let doing = previous.get(id.as_str()).and_then(|value| value.map(str::to_owned));
            rebuilt.push(Todo {
                id: Some(id),
                text,
                status: parse_status(status),
                doing,
                priority: None,
                after: todo_ids_of(task, "blockedBy"),
            });
        }
        if rebuilt == self.items {
            return false;
        }
        self.items = rebuilt;
        true
    }

    fn apply_statuses(&mut self, value: &Value) -> bool {
        let Some(statuses) = value.get("statuses").and_then(Value::as_array) else {
            return false;
        };
        let mut changed = false;
        for entry in statuses {
            let (Some(id), Some(status)) = (str_of(entry, "id"), str_of(entry, "status")) else {
                continue;
            };
            let parsed = parse_status(status);
            if let Some(item) = self.items.iter_mut().find(|item| item.id.as_ref().map(TodoId::as_str) == Some(id))
                && item.status != parsed
            {
                item.status = parsed;
                changed = true;
            }
        }
        changed
    }
}

/// Parses a task status string from Claude's task tools or `system/task_list_statuses`.
pub(in crate::claude) fn parse_status(raw: &str) -> TodoStatus {
    match raw {
        "pending" => TodoStatus::Pending,
        "in_progress" => TodoStatus::InProgress,
        "completed" => TodoStatus::Done,
        "deleted" => TodoStatus::Cancelled,
        _ => TodoStatus::Unknown,
    }
}

fn is_subagent(value: &Value, by: Option<&SubagentId>) -> bool {
    by.is_some() || str_of(value, "parent_tool_use_id").is_some()
}

fn is_internal(input: &Value) -> bool {
    input
        .get("metadata")
        .and_then(|meta| meta.get("_internal"))
        .is_some_and(|flag| !flag.is_null() && *flag != Value::Bool(false))
}

fn non_empty(value: &Value, key: &str) -> Option<String> {
    str_of(value, key).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

fn todo_ids_of(value: &Value, key: &str) -> Vec<TodoId> {
    value.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(TodoId::from).collect()
}

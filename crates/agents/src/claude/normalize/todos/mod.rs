//! The agent's current task list, reconstructed from `TaskCreate`, `TaskUpdate`, `TaskList` and
//! `system/task_list_statuses`.

#[cfg(test)]
mod tests;

mod tracker;

pub(super) use tracker::Todos;
pub(in super::super) use tracker::parse_status;

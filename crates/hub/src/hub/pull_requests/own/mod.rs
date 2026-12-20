//! Each workspace's own pull request: the one of the branch on GitHub its checked-out branch's upstream pushes to. Two
//! workspaces on one branch have the same one.

mod asking;
mod cached;
mod judging;
mod reading;
mod scopes;
#[cfg(test)]
mod tests;

pub(in crate::hub::pull_requests) use asking::WorkspaceRead;
pub(in crate::hub) use judging::found_on_another_branch;
pub(in crate::hub::pull_requests) use scopes::WaitsRead;

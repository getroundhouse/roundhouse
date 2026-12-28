mod advancing;
mod after_turn;
mod archiving;
mod emptying;
mod ephemeral;
mod moving;
mod naming;
mod project;
mod starts;
pub(in crate::hub) use starts::StartWorkspace;
#[cfg(test)]
mod tests;

mod workspace_actions;
mod worktree_moves;
#[cfg(any(test, feature = "testing"))]
pub(super) use naming::name_taken;
pub(in crate::hub) use workspace_actions::WorkspaceToMake;

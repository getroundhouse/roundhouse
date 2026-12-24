mod inserting;
mod placement;
mod readiness;
#[cfg(test)]
mod tests;

mod unmade;
mod workspace_rows;

pub use placement::WorkspacePlacement;
pub(super) use readiness::start_move_on;
pub use workspace_rows::{Ended, Move};
pub(super) use workspace_rows::{WorkspaceColumns, insert_workspace_on, workspace_from_row, workspace_on};

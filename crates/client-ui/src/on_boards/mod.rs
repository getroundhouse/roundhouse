//! Parts of the app drawn only for design boards.

mod chatgpt;
mod stations;
mod workspace_popover;

pub use chatgpt::{PlanView, chatgpt};
pub use stations::{StationView, station_view};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_popover};

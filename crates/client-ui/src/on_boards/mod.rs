//! The workspace popover, station card and project visits, drawn only for design boards.

mod project_stations;
mod stations;
mod workspace_popover;

pub use project_stations::{Atlas, atlas, atlas_entry};
pub use stations::{StationView, station_view};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_popover};

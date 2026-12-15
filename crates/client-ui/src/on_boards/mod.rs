//! Parts of the app drawn only for design boards.

mod approval;
mod chatgpt;
mod goals;
mod performance;
mod project_providers;
mod settings_rows;
mod stations;
mod transcript_search;
mod workspace_popover;

pub use approval::Approval;
pub use chatgpt::{PlanView, chatgpt};
pub use goals::{
    GoalCard, GoalPlace, GoalView, OBJECTIVE as GOAL_OBJECTIVE, blocked_controls, goal_card, goal_heading,
};
pub use performance::{StatsArea, StatsTime, performance_setting, performance_stats};
pub use project_providers::{
    Build, ImageChange, ProviderPage, ProviderView, Reason, SettingsPage, SettingsWindow, machine_providers,
    project_image_approval, provider_page, settings_window,
};
pub use protocol::model::ImageState as HistoryImage;
pub use settings_rows::{AccountLayout, account_rows, build_rows, image_actions};
pub use stations::{StationView, station_view};
pub use transcript_search::{PreviewMatch, TranscriptResults, transcript_matches, transcript_results};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_link_hover, workspace_popover};

pub use crate::{Response, TranscriptCard};

//! Parts of the app drawn only for design boards.

mod active_goal;
mod approval;
mod chatgpt;
mod goal_questions;
mod goals;
mod performance;
mod project_archive;
mod project_providers;
mod request_icons;
mod settings_rows;
mod stations;
mod switching_agents;
mod workspace_popover;

pub use active_goal::{TrayContents, active_goal};
pub use approval::Approval;
pub use chatgpt::{PlanView, chatgpt};
pub use goal_questions::{Reminders, goal_and_questions};
pub use goals::{
    GoalCard, GoalPlace, GoalView, OBJECTIVE as GOAL_OBJECTIVE, blocked_controls, goal_card, goal_heading,
};
pub use performance::{RelayUse, StatsArea, StatsTime, network_relay, performance_stats, relay_hover};
pub use project_archive::{ArchivePrompt, archive_prompt};
pub use project_providers::{
    Build, ImageChange, ProviderPage, ProviderView, Reason, SettingsPage, SettingsWindow, machine_providers,
    project_image_approval, provider_page, settings_window,
};
pub use protocol::model::ImageState as HistoryImage;
pub use request_icons::request_icons;
pub use settings_rows::{AccountLayout, account_rows, build_rows, image_actions};
pub use stations::{StationView, station_view};
pub use switching_agents::{AgentMenu, agent_picker};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_link_hover, workspace_popover};

pub use crate::{Response, TranscriptCard};

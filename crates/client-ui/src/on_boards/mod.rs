//! Parts of the app drawn only for design boards.

mod active_goal;
mod approval;
mod chatgpt;
mod computer_access;
mod connection;
mod goal_questions;
mod goals;
mod local_storage;
mod mcp_catalog;
mod mcp_oauth;
mod model_selection;
mod notices;
mod performance;
mod project_archive;
mod project_aws;
mod project_providers;
mod request_icons;
mod settings_rows;
mod stations;
mod switching_agents;
mod titles;
mod usage_card;
mod workspace_popover;
mod workspace_starts;
mod writing;

pub use active_goal::{TrayContents, active_goal};
pub use approval::Approval;
pub use chatgpt::chatgpt_usage;
pub use computer_access::{ComputerAccess, computer_access};
pub use connection::RouteSample;
pub use goal_questions::{Reminders, goal_and_questions};
pub use goals::{
    GoalCard, GoalPlace, GoalView, OBJECTIVE as GOAL_OBJECTIVE, blocked_controls, goal_card, goal_heading,
};
pub use local_storage::{FolderChange, storage_dialog, unavailable_storage};
pub use mcp_catalog::{CatalogName, CatalogView, mcp_catalog};
pub use mcp_oauth::{
    ClientExample, ClientScene, ClientTask, DirectoryCase, DirectoryView, Example as OAuthExample, OAuthView,
    Permissions as OAuthPermissions, Refusal as OAuthRefusal, directory, mcp_oauth, oauth_clients,
};
pub use model_selection::{
    CatalogStudy, LevelStudy, ModelLayout, ModelScene, ModelWindow, QueueStudy, model_selection,
};
pub use notices::{ArchiveStage, archive_rows};
pub use performance::{StatsArea, StatsTime, connection, performance_stats};
pub use project_archive::{ArchivePrompt, archive_prompt};
pub use project_aws::{AwsPage, AwsRequest, AwsWindow, RoleState, Service, aws_approval, aws_window};
pub use project_providers::{
    Build, ImageChange, ProviderPage, ProviderView, Reason, SettingsPage, SettingsWindow, machine_providers,
    project_image_approval, provider_page, settings_window,
};
pub use protocol::model::ImageState as HistoryImage;
pub use request_icons::request_icons;
pub use settings_rows::{LoginSet, ProviderSet, build_rows, image_actions, login_rows, machine_table, provider_rows};
pub use stations::{StationView, station_view};
pub use switching_agents::{AgentMenu, agent_picker};
pub use titles::{TitleSettings, TitleTiming, title_setting, title_settings, title_tabs};
pub use usage_card::{UsageChat, usage_card};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_link_hover, workspace_popover};
pub use workspace_starts::{StartView, StartWindow, workspace_start};
pub use writing::{Comment, Drafts, Queue, Reply, WritingSample, drafts, proposal_fields};

pub use crate::{Response, TranscriptCard};

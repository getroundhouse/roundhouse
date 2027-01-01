//! Parts of the app drawn only for design boards.

mod active_goal;
mod chatgpt;
mod comment_saving;
mod computer_access;
mod connection;
mod goal_questions;
mod goals;
mod hub_status;
mod local_storage;
mod mcp_catalog;
mod mcp_oauth;
mod mcp_sign_in;
mod model_selection;
mod notices;
mod performance;
mod project_archive;
mod project_providers;
mod push_access;
mod request_icons;
mod right_click_menus;
mod settings_rows;
mod stations;
mod switching_agents;
mod usage_card;
mod workspace_popover;
mod workspace_starts;
mod writing;

pub use active_goal::{TrayContents, active_goal};
pub use chatgpt::chatgpt_usage;
pub use comment_saving::{CommentSave, comment_details, comment_save, comment_tabs, comment_wait, comment_workspace};
pub use computer_access::{ComputerAccess, computer_access};
pub use connection::RouteSample;
pub use goal_questions::{Reminders, goal_and_questions};
pub use goals::{
    GoalCard, GoalPlace, GoalView, OBJECTIVE as GOAL_OBJECTIVE, blocked_controls, goal_card, goal_heading,
};
pub use hub_status::{HubStatus, hub_corner, hub_menu};
pub use local_storage::{FolderChange, storage_dialog, unavailable_storage};
pub use mcp_catalog::{CatalogName, CatalogView, mcp_catalog};
pub use mcp_oauth::{
    ClientExample, ClientScene, ClientTask, DirectoryCase, DirectoryView, Example as OAuthExample, OAuthView,
    Permissions as OAuthPermissions, directory, mcp_oauth, oauth_clients,
};
pub use mcp_sign_in::{McpIssue, McpSignIn, approval_host, approval_menu, sign_in_problem, sign_in_rows};
pub use model_selection::{
    CatalogStudy, LevelStudy, ModelLayout, ModelScene, ModelWindow, QueueStudy, model_selection,
};
pub use notices::{ArchiveStage, archive_rows};
pub use performance::{StatsArea, StatsTime, connection, performance_stats};
pub use project_archive::{ArchivePrompt, archive_prompt};
pub use project_providers::{
    Build, ImageChange, ProviderPage, ProviderView, Reason, SettingsPage, SettingsWindow, machine_providers,
    project_image_approval, provider_page, settings_window,
};
pub use protocol::model::ImageState as HistoryImage;
pub use push_access::{PushCase, push_access, push_title};
pub use request_icons::request_icons;
pub use right_click_menus::{RightClicked, right_click_menu};
pub use settings_rows::{LoginSet, ProviderSet, build_rows, image_actions, login_rows, machine_table, provider_rows};
pub use stations::{StationView, station_view};
pub use switching_agents::{AgentMenu, agent_picker};
pub use usage_card::{UsageChat, usage_card};
pub use workspace_popover::{OverWorkspace, WorkspaceView, over_workspace, workspace_link_hover, workspace_popover};
pub use workspace_starts::{StartView, StartWindow, workspace_start};
pub use writing::{Comment, Drafts, Queue, Reply, WritingSample, drafts, proposal_fields};

pub use crate::{Response, TranscriptCard};

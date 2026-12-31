//! What every app draws of a hub's workspaces and chats. A chat's transcript is `client-transcript`'s, which uses this.

#![warn(clippy::wildcard_enum_match_arm)]

mod agent_picker;
mod approval;
pub mod attached;
mod attachment_failure;
pub mod build_history;
pub mod chat_column;
pub mod chatgpt;
pub mod collections;
mod command;
mod composer;
mod composer_tray;
pub mod computer_access;
mod couldnt_start;
pub mod dictation_model;
pub mod dictation_status;
pub mod diff;
mod editor_reads;
pub mod goals;
mod hub_start;
pub mod limit_bar;
pub mod line_comment;
mod live_chips;
pub mod local_storage;
pub mod mcp_catalog;
pub mod mcp_oauth;
pub mod mcp_sign_in;
mod message_editor;
mod model_lookup;
mod model_picker;
pub mod model_selection;
mod needs_updating;
pub mod on_boards;
pub mod patch;
pub mod performance;
pub mod plan_mode;
pub mod project_archive;
mod query;
mod question_review;
pub mod recordings;
mod recovery;
pub mod references;
pub mod review;
mod satin;
pub mod script;
pub mod sidebar;
mod signal;
#[cfg(test)]
mod stand_in;
mod stations;
mod status_box;
mod subscription;
pub use editor_reads::EditorReads;
mod tool_server_icon;
mod transcript_card;
pub mod usage_card;
mod workspace_menu;
mod workspace_popover;
pub mod workspace_start;
mod writing;

pub use agent_picker::{AgentPicker, ChatChoice};
pub use approval::Approval;
pub use command::{CommandHandle, use_command};
pub use composer::{Composer, PromptLayout};
pub use composer_tray::{
    StepsTrayState, TRAY_ROWS_MOST_HEIGHT, composer_tray, queued_edit_buttons, queued_prompt_height, queued_prompt_row,
    queued_prompts, steps_tray,
};
pub use couldnt_start::{CouldntStart, couldnt_start};
pub use hub_start::{HubStart, HubUpdate, WaitingForHub, waiting_for_hub};
pub use live_chips::{Destination, LinkedProposal, LiveChip};
pub use message_editor::{MessageEditor, MessageOptions};
pub use model_lookup::FollowedModels;
pub use model_picker::{Picked, model_label, model_picker};
pub use needs_updating::{NeedsUpdating, needs_updating};
pub use query::{QueryHandle, QueryTask, replace_query, use_query};
pub use question_review::{FrontReminder, QuestionReview};
pub use signal::{chat_signal, mark_row, recorded_work, sign, work, work_not_known, workspace_signal};
pub use stations::Station;
pub use status_box::{Action, StatusBox, Tone};
pub use subscription::{SubscriptionHandle, follow_list, use_subscription};
pub use tool_server_icon::ToolServerIcon;
pub use transcript_card::{CardLocation, CardReview, CardVisibility, Response, TranscriptCard};
pub use workspace_menu::{Choose, WorkspaceMenu, marking_and_renaming};
pub use workspace_popover::{WorkspaceDetails, push_title, push_width, workspace_warning};

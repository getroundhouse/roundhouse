//! What every client shares, with no UI and no async runtime. Calls block, so they belong on a background thread, and
//! subscriptions deliver through a channel that threads and async tasks can both read.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod add_project;
pub mod calls;
pub mod conversation;
pub mod diagnostics;
pub mod drawn;
pub mod file_text;
pub mod follows;
pub mod goals;
pub mod hints;
pub mod link;
pub mod marking;
pub mod mcp_catalog;
pub mod mcp_oauth;
pub mod moving;
pub mod prompt_cache;
pub mod records;
pub mod refusals;
pub mod restarting;
pub mod session_log;
pub mod standing;
pub mod tasks;
pub mod this_device;
pub mod tool_server_checks;
pub mod tool_server_edits;
pub mod tool_servers;
pub mod tool_sign_ins;
pub mod unsaved_edit;
pub mod waits;
pub mod workspace_lines;
pub mod workspace_order;

mod agents;
mod approval;
mod attachments;
mod client;
mod drafts;
mod hub;
mod new_chat;
mod sending;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in_hub;

pub use agents::Agents;
pub use approval::{Answered, Approval, Given, ToolUseAnswer, ToolUseAsked, claims_of_the_asker};
pub use attachments::{FileToSend, NotAttached};
pub use client::{
    AdminConnection, ChipFeed, ChipKey, ChipView, ClientError, Commands, Connection, ControlConnection, Ended, Ends,
    FollowError, FollowedWorkspace, HubAdmin, IdleStop, Introduction, Invitation, ListWatch, LiveItem, LiveLog,
    OlderSide, OpenFile, OpenSession, OpenTerminal, Opening, Pointer, Prepared, PreparedRename, ProjectLink,
    ProjectWatch, RecordsFeed, Renamed, Reply, RepositorySelection, Restart, Result, Scheduled, Search, Searched,
    SelectBy, Streams, Stretch, Subscription, SubscriptionItem, ToolServerSaving, Transport, View, Visibility, Work,
    hub_is_missing, new_account_sign_in_id, new_attachment_id, new_device_id, new_github_sign_in_id, new_message_id,
    new_request_id, new_terminal_id, new_tool_server_id, new_tool_sign_in_id, restart_hub, stop_hub_by,
    stop_hub_if_idle, stop_hub_if_still_by, transcripts,
};
#[cfg(any(test, feature = "testing"))]
pub use client::{Open, PipeChannels, PipeClose, PipeEnd, PipeReader, PipeWriter, pipe, pipe_dialed_as};
pub use drafts::{CameBack, DraftChange, DraftKey, Drafts, FilesFor, KeptDraft, NotReadBack, ReadBack};
#[cfg(any(test, feature = "testing"))]
pub use hub::LinkHeld;
#[cfg(any(test, feature = "testing"))]
pub use hub::OnHub;
pub use hub::{Hub, Round, StopIfIdle};
pub use new_chat::new_chat_settings;
pub use rrpc_views::Published;
pub use sending::{NotTaken, Taking, Written};

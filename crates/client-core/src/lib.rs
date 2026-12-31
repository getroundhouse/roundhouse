//! What every client shares, with no UI. Apps create and own the Tokio runtime and pass a handle in.
//! Calls that still block belong on a background thread. Subscriptions deliver through a channel that threads and async
//! tasks can both read.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod add_project;
pub mod calls;
pub mod chat_selection;
pub mod chat_settings;
pub mod chat_waits;
pub mod comparison;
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
pub mod runtime;
pub mod standing;
pub mod tasks;
pub mod this_device;
pub mod tool_server_checks;
pub mod tool_server_edits;
pub mod tool_servers;
pub mod tool_sign_ins;
pub mod transcript_log;
pub mod unsaved_edit;
pub mod waits;
pub mod workspace_lines;
pub mod workspace_order;

mod agents;
mod approval;
mod attachments;
mod client;
mod command_status;
mod data;
mod drafts;
mod hub;
mod new_chat;
mod sending;
#[cfg(any(test, feature = "testing"))]
mod stand_in_feed;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in_hub;

pub use agents::Agents;
pub use approval::{Answered, Approval, Given, ToolUseAnswer, ToolUseAsked, claims_of_the_asker};
pub use attachments::{FileToSend, NotAttached};
pub use client::{
    ApplicationChannel, ChatError, ChipFeed, ChipKey, ChipView, ClientError, Commands, Connection, ControlConnection,
    Ended, Ends, FollowError, FollowedTerminals, FollowedWorkspace, HearsStart, Introduction, Invitation, ListWatch,
    OlderSide, OpenFile, OpenTerminal, Opening, Pointer, Prepared, RecordsFeed, Reply, Restart, Result, Scheduled,
    SelectBy, Serves, Streams, Subscription, SubscriptionItem, ToolServerSaving, TranscriptBookmark, TranscriptReader,
    Transport, View, Work, hub_is_missing, new_access_id, new_account_sign_in_id, new_attachment_id, new_device_id,
    new_github_sign_in_id, new_message_id, new_request_id, new_terminal_id, new_tool_server_id, new_tool_sign_in_id,
    new_workspace_request, restart_hub, transcripts,
};
#[cfg(any(test, feature = "testing"))]
pub use client::{Open, PipeChannels, PipeClose, PipeEnd, PipeReader, PipeWriter, pipe, pipe_dialed_as};
pub use command_status::CommandStatus;
pub use data::Data;
pub use drafts::{CameBack, DraftChange, DraftKey, Drafts, FilesFor, KeptDraft, NotReadBack, ReadBack};
#[cfg(any(test, feature = "testing"))]
pub use hub::LinkHeld;
#[cfg(any(test, feature = "testing"))]
pub use hub::OnHub;
pub use hub::{Hub, Round, SelectedChat};
pub use new_chat::new_chat_request;
pub use rrpc_views::Published;
pub use sending::{NotTaken, Taking, Written};

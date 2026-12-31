//! What a desktop app, CLI or phone says to a hub. Each request names the type the hub answers it with, as [`Request`]
//! does, so a reply of any other kind fails in one place.

pub mod account_limits;
pub mod account_sign_ins;
pub mod accounts;
pub mod admin;
pub mod agent_catalog;
pub mod attachments;
pub mod aws;
pub mod background;
pub mod chat_controls;
pub mod chat_drafts;
pub mod chat_lists;
pub mod chat_references;
pub mod comments;
pub mod connection;
pub mod drafts;
pub mod prompts;
pub mod queue;
pub mod voice;

pub mod chats;
mod feed;
pub mod files;
pub mod github;
pub mod github_accounts;
pub mod github_apps;
pub mod github_repositories;
mod hello;
pub mod hub;
pub mod listed;
pub mod log;
pub mod machines;
pub mod mcp_oauth;
pub mod new_workspace;
pub mod pairing;
pub mod project_tool_servers;
pub mod projects;
pub mod proposals;
pub mod providers;
pub mod reader;
pub mod records;
pub mod references;
pub mod related_records;
mod request;
pub mod roundhouse_link;
pub mod sidebar;
pub mod startup;
pub mod subscriptions;
pub mod switches;
pub mod system_permissions;
pub mod telemetry;
pub mod terminals;
pub mod titles;
pub mod tool_server_checks;
pub mod tool_server_saves;
pub mod tool_servers;
pub mod tool_sign_ins;
pub mod transcripts;
pub mod updates;
pub mod v7;
pub mod window;
mod workspace_detail;
pub mod workspaces;

pub use feed::{HubNotice, ObservationNotice, RecordNotice};
pub use hello::{Hello, HelloReply, HubRefusing};
pub use request::{ClientRequest, Incoming, Respond};

mod errors;
mod messages;
pub use errors::{ApiError, ErrorCode, error_chain};
pub use messages::{
    CLIENT_PROTOCOL_VERSION, ClientFrame, ClientResponse, HUB_SPEAKS, HubFrame, HubStart, HubStatus, Outcome, Reply,
    ReplyOutcome, Request,
};

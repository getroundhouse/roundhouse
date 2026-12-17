mod account;
mod admin;
mod agent_list;
mod api;
mod application;
mod at_level;
mod chips;
mod commands;
mod exchange;
// Goes at client protocol 7 once views replace the records feed and the records folded in from JSON replies.
mod feed;
mod files;
// Goes at client protocol 7 once views take over the threads that resubscribe on each connection.
mod follow;
mod github_account;
mod github_app;
mod introduction;
mod lines;
mod lists;
mod live_log;
mod older_side;
mod open_file;
mod open_session;
mod open_terminal;
mod options;
mod outline;
#[cfg(any(test, feature = "testing"))]
mod pipe;
mod places;
mod projects;
pub(crate) use lists::Views;
pub use lists::{ListWatch, ProjectWatch};
pub use projects::{PreparedRename, ProjectLink, Scheduled, Work};
mod prompts;
mod proposals;
mod providers;
#[cfg(test)]
pub(crate) mod queries;
mod queueing;
mod repositories;
mod rrpc_error;
mod sent_call;
mod switches;
mod terminals;
mod titles;
pub use titles::Renamed;
mod tool_server;
mod tool_server_saving;
mod tool_sign_in;
pub mod transcripts;
mod typed;
mod updates;
mod workspace_level;

pub use admin::{
    AdminConnection, HubAdmin, IdleStop, Restart, restart_hub, stop_hub_by, stop_hub_if_idle, stop_hub_if_still_by,
};
pub use api::{new_attachment_id, new_device_id, new_message_id, new_request_id, new_terminal_id};
pub use chips::{ChipFeed, ChipKey, ChipView};
pub use commands::{Commands, Reply};
pub use feed::{RecordsFeed, Visibility};
pub(crate) use follow::Carried;
pub use follow::FollowError;
pub use github_account::new_github_sign_in_id;
pub use introduction::{ControlConnection, Introduction};
pub(crate) use lines::Place;
pub use live_log::{LiveItem, LiveLog};
pub use older_side::OlderSide;
pub use open_file::{OpenFile, Opening};
pub use open_session::{OpenSession, Search, Searched, Stretch, View};
pub use open_terminal::{OpenTerminal, Pointer, SelectBy};
#[cfg(any(test, feature = "testing"))]
pub use pipe::{PipeChannels, PipeClose, PipeEnd, PipeReader, PipeWriter, pipe, pipe_dialed_as};
pub(crate) use queueing::Shown;
pub use repositories::RepositorySelection;
pub use tool_server::new_tool_server_id;
pub use tool_server_saving::ToolServerSaving;
pub use tool_sign_in::{new_account_sign_in_id, new_tool_sign_in_id};
#[cfg(any(test, feature = "testing"))]
pub use transport::Open;
pub use transport::{Ends, Streams, Transport};
pub use workspace_level::FollowedWorkspace;

#[cfg(test)]
mod tests;

mod connection;
mod frames;
mod oauth;
mod subscribing;
pub(crate) use connection::Lasting;
#[cfg(test)]
use connection::SUBSCRIPTION_CAPACITY;
pub use connection::{ClientError, Connection, Ended, Prepared, Result, SubscriptionItem, hub_is_missing};
pub use subscribing::Subscription;

mod transport;

mod devices;
mod pairing;
pub use pairing::Invitation;

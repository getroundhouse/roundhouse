mod account;
mod api;
mod application;
mod application_channel;

mod chat_commands;
pub(crate) use chat_commands::DraftAttempt;
mod chips;
mod commands;
mod error;
mod exchange;
mod lifecycle;
// Goes at client protocol 7 once views replace the records feed and the records folded in from JSON replies.
mod feed;
mod files;
// Goes at client protocol 7 once views take over the threads that resubscribe on each connection.
mod follow;
mod github_account;
mod github_app;
mod introduction;
mod lines;
#[cfg(test)]
mod list_watch_tests;
mod lists;
mod marks;
mod older_side;
mod open_file;
mod open_terminal;
mod passages;
#[cfg(any(test, feature = "testing"))]
mod pipe;
mod transcript_reader;
pub use application::{Scheduled, Work};
pub use application_channel::ApplicationChannel;
pub use lists::ListWatch;
pub(crate) use lists::Lists;
mod prompts;
mod proposals;
#[cfg(test)]
pub(crate) mod queries;
mod queueing;
mod send;
mod sent_call;
mod spoken;
pub(crate) use spoken::{SpeechBatch, Spoken};
mod switches;
mod terminals;
mod tool_server;
mod tool_server_saving;
mod tool_sign_in;
pub mod transcripts;
mod typed;
mod updates;
mod workspace_reads;
mod workspaces;

pub use api::{new_access_id, new_attachment_id, new_device_id, new_message_id, new_request_id, new_terminal_id};
pub use chips::{ChipFeed, ChipKey, ChipView};
pub use commands::{Commands, Reply};
pub use feed::RecordsFeed;
pub(crate) use follow::Carried;
pub use follow::FollowError;
pub use github_account::new_github_sign_in_id;
pub use introduction::{ControlConnection, HearsStart, Introduction, Serves};
pub use lifecycle::{Restart, restart_hub};
pub(crate) use lines::Place;
pub use older_side::OlderSide;
pub use open_file::{OpenFile, Opening};
pub use open_terminal::{OpenTerminal, Pointer, SelectBy};
#[cfg(any(test, feature = "testing"))]
pub use pipe::{PipeChannels, PipeClose, PipeEnd, PipeReader, PipeWriter, pipe, pipe_dialed_as};
pub(crate) use queueing::Shown;
pub use tool_server::new_tool_server_id;
pub use tool_server_saving::ToolServerSaving;
pub use tool_sign_in::{new_account_sign_in_id, new_tool_sign_in_id};
pub use transcript_reader::{TranscriptBookmark, TranscriptReader, View};
#[cfg(any(test, feature = "testing"))]
pub use transport::Open;
pub use transport::{Ends, Streams, Transport};
pub use workspace_reads::{FollowedTerminals, FollowedWorkspace};
pub use workspaces::new_workspace_request;

#[cfg(test)]
mod tests;

mod connection;
mod frames;
mod oauth;
mod subscribing;
pub(crate) use connection::Lasting;
#[cfg(test)]
use connection::SUBSCRIPTION_CAPACITY;
pub use connection::{Connection, Ended, Prepared, SubscriptionItem};
pub(crate) use error::NO_RESPONSE;
pub use error::{ClientError, Result, hub_is_missing};
pub use subscribing::Subscription;

mod transport;

mod pairing;
pub use pairing::Invitation;
pub use prompts::ChatError;

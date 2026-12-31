mod chat_commands;
mod chat_lists;

mod chats;
mod github_logins;
mod prompts;
mod voice;
// Goes at client protocol 8. Clients on 6 rely on the order of requests on the control stream.
mod in_order;
mod lists;
mod machines;

mod outline;
mod projects;
mod proposals;
mod providers;
mod readers;
mod related_records;
mod roundhouse_link;
mod sidebar;
mod startup;
mod status;
// Goes at client protocol 8. Clients on 6 can send JSON calls on independent streams.
mod streams;
// Goes at client protocol 8. JSON subscription IDs tie `subscribe` and `subscribing` together.
mod subscribe;
mod subscribing;
mod switches;
mod telemetry;
mod terminals;
mod titles;
mod transcripts;
mod updates;
mod watch_rows;
mod workspace_detail;
mod workspaces;

mod connection;
use connection::{Closer, Connection, Outgoing};
pub(crate) use connection::{serve_dialed, serve_early, serve_local};
pub(crate) use startup::Early;

mod account_limits;
mod activity;
mod agent_accounts;
mod agent_catalog;
mod attachments;
mod aws;
mod computer_access;
mod oauth;
mod pairing;
// Goes at client protocol 8.
mod dispatch;
mod hello;
// Goes at client protocol 8 once JSON retries expire. Shared operation receipts can outlive this reply format.
mod replay;
mod rpc;
#[cfg(feature = "testing")]
pub(crate) mod seven;

#[cfg(test)]
mod tests;

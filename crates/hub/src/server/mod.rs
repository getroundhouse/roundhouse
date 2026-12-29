// Goes at client protocol 8. Clients on 6 rely on the order of requests on the control stream.
mod chat_views;
mod chats;
mod github_logins;
mod in_order;
mod lists;
mod machines;
mod marks;
mod outline;
mod projects;
mod proposals;
mod providers;
// Goes at client protocol 8. The JSON session feed sends events and live output through this pump.
mod pump;
mod readers;
mod roundhouse_link;
mod session_records;
mod sidebar;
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
mod workspaces;

mod connection;
use connection::{Closer, Connection, Outgoing};
pub(crate) use connection::{PUMP_PAGE_EVENTS, serve_dialed, serve_local};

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

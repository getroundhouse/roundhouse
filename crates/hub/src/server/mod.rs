// Goes at client protocol 8. Clients on 6 rely on the order of requests on the control stream.
mod in_order;
mod lists;
mod projects;
mod proposals;
mod providers;
// Goes at client protocol 8. The JSON session feed sends events and live output through this pump.
mod pump;
mod repositories;
mod status;
// Goes at client protocol 8. Only 6 mixes JSON and binary calls on independent streams.
mod streams;
// Goes at client protocol 8. JSON subscription IDs tie `subscribe` and `subscribing` together.
mod subscribe;
mod subscribing;
mod switches;
mod terminals;
mod titles;
mod transcripts;
mod updates;

mod connection;
use connection::{Closer, Connection, Outgoing};
pub(crate) use connection::{PUMP_PAGE_EVENTS, serve_dialed, serve_local};

mod activity;
mod admin;
mod agent_catalog;
mod attachments;
mod oauth;
mod pairing;
// Goes at client protocol 8 for application requests. Keep the three calls allowed before Hello.
mod dispatch;
mod hello;
// Goes at client protocol 8 once JSON retries expire. Shared operation receipts can outlive this reply format.
mod replay;
mod rpc;
#[cfg(feature = "testing")]
mod seven;

#[cfg(test)]
mod tests;

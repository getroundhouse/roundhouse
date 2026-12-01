//! A stand-in for an MCP server, its authorization server and the person's browser, on 127.0.0.1, for this crate's
//! tests and the hub's. It checks what it's asked as an authorization server does.
#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

pub use waiting::Gate;
mod asked;
pub use asked::Asked;
mod authorization;
mod metadata;
mod registering;
mod replies;
mod script;
pub use script::{
    Asks, Iss, MetadataAt, Person, Query, Refreshing, Registers, Says, SaysAllowed, Script, ServerMetadataAt, Wants,
};
mod serving;
pub use serving::StandIn;
mod tokens;

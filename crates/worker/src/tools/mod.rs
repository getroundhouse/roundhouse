#[cfg(test)]
use std::net::SocketAddr;
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use tokio::net::TcpSocket;

mod browser;
mod calls;
mod changes;
mod computer;
mod definition;
mod files;
mod http;
mod hub;
pub(crate) use hub::HubCalls;
mod input;
mod listings;
pub(crate) use listings::{Listing, Source};
mod mcp;
mod proxy;
#[cfg(test)]
mod tests;

mod server;
#[cfg(test)]
pub(crate) mod stand_in_hub;
use calls::key_of;
pub use computer::ComputerHelper;
pub(crate) use computer::{Computers, Lease};
#[cfg(any(test, feature = "testing"))]
pub use http::TestToolsV8;
use protocol::mcp::call_of;
pub(crate) use server::{Addresses, Caller, Given, ServeError, Tools};
use server::{BROWSER_PATH, COMPUTER_PATH, PATH};
#[cfg(test)]
use server::{Serving, answered, listen};

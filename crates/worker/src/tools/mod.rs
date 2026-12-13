#[cfg(test)]
use std::net::SocketAddr;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use tokio::net::TcpSocket;

#[cfg(test)]
use crate::asks::Asks;

mod browser;
mod calls;
mod computer;
mod definition;
mod files;
mod http;
mod input;
mod listings;
pub(crate) use listings::{Listing, Source};
mod mcp;
mod proxy;
#[cfg(test)]
mod tests;

mod server;
use calls::key_of;
pub use computer::ComputerHelper;
pub(crate) use computer::{Computers, Lease};
use protocol::mcp::call_of;
pub(crate) use server::{Addresses, Caller, Tools};
use server::{BROWSER_PATH, COMPUTER_PATH, PATH};
#[cfg(test)]
use server::{Serving, answered, listen};

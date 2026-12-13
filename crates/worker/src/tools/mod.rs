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
mod diff_comments;
mod follows;
mod http;
mod input;
mod listings;
pub(crate) use listings::{Listing, Source};
mod mcp;
mod project;
mod proposals;
mod proxy;
mod pull_request;
mod pull_requests;
mod reads;
mod schema;
#[cfg(test)]
mod tests;
mod values;
mod wait;
mod workspaces;

mod server;
use calls::{call_of, key_of};
pub use computer::ComputerHelper;
pub(crate) use computer::{Computers, Lease};
pub(crate) use server::{Addresses, Caller, Tools};
use server::{BROWSER_PATH, COMPUTER_PATH, PATH};
#[cfg(test)]
use server::{Serving, answered, listen};

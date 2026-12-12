#[cfg(test)]
use std::net::SocketAddr;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use protocol::Build;
#[cfg(test)]
use tokio::net::TcpSocket;

#[cfg(test)]
use crate::asks::Asks;

mod browser;
mod calls;
mod diff_comments;
mod follows;
mod http;
mod mcp;
mod proposals;
mod proxy;
mod pull_request;
mod pull_requests;
#[cfg(test)]
mod tests;
mod wait;

mod server;
use calls::{call_of, key_of};
pub(crate) use server::{Addresses, Caller, Tools};
use server::{BROWSER_PATH, PATH};
#[cfg(test)]
use server::{Serving, answered, listen};

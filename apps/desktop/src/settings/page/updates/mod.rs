//! The app and an on-demand hub share a release. A service checks its own channel.
mod pages;
mod service;

pub(crate) use pages::Releases;
pub(super) use pages::{app, hub};

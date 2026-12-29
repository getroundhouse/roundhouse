//! The hub signs in, and this device only has the browser, so it listens, and keeps nothing it hears once the hub
//! has answered.

mod attempts;
mod page;
mod sent_back;
mod signing_in;
#[cfg(all(test, unix))]
mod tests;
mod under_way;
mod words;

pub(crate) use attempts::ToolSigningIn;
pub(crate) use page::listen_for_plan;
pub(crate) use under_way::{EditedServer, NewServer, SignInTo, Stands, UnderWay};

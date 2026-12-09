//! Each workspace's private session in the hub's browser, with a tab for each chat. In the hub's data directory,
//! `browser/` holds the builds of Chrome, the profile of the browser that runs, and its log, `chrome.log`.

mod builds;
mod keeper;
mod sessions;
mod starting;
mod table;
#[cfg(test)]
pub(crate) mod tests;
mod tools;

pub use builds::BrowserBuilds;
pub(crate) use sessions::{BrowserError, BrowserSessions, ChatTab};
pub(crate) use starting::runs_here;
pub(crate) use table::Closed;
pub(crate) use tools::BrowserCall;

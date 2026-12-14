//! Each workspace's private session in the hub's browser, with a tab for each chat. In the hub's data directory,
//! `browser/` holds the builds of Chrome, the profile of the browser that runs, and its log, `chrome.log`.

mod acting;
mod addresses;
mod answered;
mod builds;
mod calls;
mod keeper;
mod sessions;
mod starting;
mod summaries;
mod table;
#[cfg(test)]
pub(crate) mod tests;
mod tools;
mod words;

pub(crate) use builds::HubBrowser;
pub use builds::{BrowserBuilds, HubChrome};
pub(crate) use calls::{BrowserCall, NotACall};
pub(crate) use sessions::{BrowserError, BrowserSessions, ChatTab};
pub(crate) use table::Closed;

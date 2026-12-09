use serde_json::Value;

use super::{acting, going};

/// Told to the agent from its first turn, as Roundhouse's own server's are, and in both versions, since none of these
/// tools needs MCP's tasks. *Unconfirmed.*
pub(crate) const INSTRUCTIONS: &str = "Chrome on the machine Roundhouse runs on, for pages a plain fetch can't read: \
    one that refuses the fetch, needs JavaScript, or needs clicking or typing. This chat has its own tab, in a session \
    this workspace's chats share, which is kept in memory only, so a site signed into stays signed in only while the \
    session lasts. It opens only `http` and `https` addresses.\n\n\
    `navigate` answers with the page's text, each link with its address, so read that first. To act on the page, \
    `snapshot` numbers what a person can act on, and `click`, `type` and `fill_form` take an element by its number, \
    which stays its element's until the page changes. Each tool that acts says what it did, as `navigate` does. \
    `evaluate` reads anything else of the page. A site that refuses an address opened directly may still be searched \
    with its own search box. A page that checks a person is there is waited for, and said if it stays. Each call \
    answers within about 40 seconds, saying if the page was still loading then.";

/// Every tool, in the order they're listed.
pub(crate) fn definitions() -> Vec<Value> {
    going::definitions().into_iter().chain(acting::definitions()).collect()
}

/// Every tool's name, as a call of another is told.
pub(super) fn names() -> Vec<String> {
    definitions().iter().filter_map(|tool| tool["name"].as_str().map(str::to_string)).collect()
}

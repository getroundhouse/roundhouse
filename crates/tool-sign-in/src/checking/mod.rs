//! Asking an MCP server for its tools at the URL the person typed, with their key, to show whether it's there, is an
//! MCP server and takes the key. Nothing it says goes further than that.

#[cfg(test)]
mod tests;

mod answer;
#[cfg(test)]
use answer::LONGEST_ANSWER;
use answer::said;
mod calls;
use calls::Calls;
mod events;
mod listing;
#[cfg(test)]
use listing::CHECK_WITHIN;
mod unreached;
use unreached::unreached;

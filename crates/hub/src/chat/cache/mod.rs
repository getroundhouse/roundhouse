#[cfg(test)]
use protocol::event::EventBody;
#[cfg(test)]
use protocol::model::{CacheRequest, PromptCache};

#[cfg(test)]
mod tests;

mod expiration;
mod telling;
#[cfg(test)]
use expiration::{after, found_expired};
pub(crate) use telling::{CacheReports, context_changed};

//! Each says it only in a chat big enough for writing the cache again to cost something, as
//! [`client_core::prompt_cache::cache_worth_telling`] says. `docs/spec/chats.md` has the rules.

#[cfg(test)]
use protocol::model::Session;

#[cfg(test)]
mod tests;

mod expiration;
#[cfg(test)]
use expiration::LONGEST_WAIT_MS;
pub(crate) use expiration::{
    clock, composer_line_changes_in_ms, expired_line, expiring_in_ms, next_change_in_ms, soonest_expiring,
    switching_note, told_of,
};

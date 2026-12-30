#[cfg(test)]
mod tests;

mod expiration;
#[cfg(test)]
use expiration::LONGEST_WAIT_MS;
pub(crate) use expiration::{
    clock, composer_line_changes_in_ms, expired_line, expiring_in_ms, next_change_in_ms, soonest_expiring,
    switching_note,
};

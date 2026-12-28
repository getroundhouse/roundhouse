//! A record stays as long as its chat does.

#[cfg(test)]
mod tests;

mod reply_rows;
pub(super) use reply_rows::{keep_reply_heard_on, replies_heard_of, replies_unheard_on};

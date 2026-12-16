//! A call's line, and how a turn draws one with what's under it.

#[cfg(test)]
mod tests;

mod call_line;
mod frame;
mod incoming;
mod parts;
mod two_rows;
mod under;

pub use call_line::{CallLine, call_line, open_button};
pub(super) use call_line::{Preview, START_CHARS, start_while_closed, title as call_title};
pub(super) use frame::{ICON, SIZE, lead, on_two_rows, opening, still_icon};
pub use incoming::{Incoming, incoming};
pub(super) use parts::set_apart;
pub(crate) use under::{denied_line, failed_line};
pub(super) use under::{drawn, hubs_prompt, missed_prompt, shown_denial, shown_failure};

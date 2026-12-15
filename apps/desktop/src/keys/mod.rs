//! The bindings handle key presses. The palette and shortcut reference read them back by action, even when the
//! search field has taken focus from the view that normally handles the action.

mod bindings;
pub(crate) mod catalog;
mod display;
pub(crate) mod search;
#[cfg(test)]
mod tests;

pub(crate) use bindings::set;
pub(crate) use catalog::SEND;
pub(crate) use display::primary;

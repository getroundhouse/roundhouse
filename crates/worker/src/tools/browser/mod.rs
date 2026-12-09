//! The `browser` server's tools, which act in the hub's browser. The hub decides everything of them, such as which tab
//! is the chat's, which addresses open and how long a call has, so each call is an ask, and each answer is passed on as
//! the hub said it.

mod acting;
mod calling;
mod definition;
mod going;
mod input;
mod server;

#[cfg(test)]
pub(super) use acting::{CLICK, FILL_FORM, HANDLE_DIALOG, PRESS_KEY, SCROLL, TYPE};
pub(super) use calling::call;
#[cfg(test)]
pub(super) use going::{EVALUATE, NAVIGATE, NAVIGATE_BACK, SNAPSHOT, TABS, TAKE_SCREENSHOT};
pub(super) use server::{INSTRUCTIONS, definitions};

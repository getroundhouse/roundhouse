//! A chat's use of the computer, through a helper process its worker starts for it, as
//! `docs/decisions/computer-use-through-cua-driver.md` says: what the worker and the helper write to each other, and
//! [`Helper`], the worker's side. The worker executable links `computer-helper`, which links Cua Driver.

mod helper;
mod lines;

pub use helper::{Failed, Helper, Limits};
pub use lines::{Action, Answer, Element, Png, ScrollDirection, Spot, Started, WindowId, read_line, write_line};

/// The mode in which a worker starts its own executable as a chat's helper.
pub const HELPER_MODE: &str = "computer-helper";

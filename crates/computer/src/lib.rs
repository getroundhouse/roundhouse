//! A chat's use of the computer, through a helper process its worker starts for it, as
//! `docs/decisions/computer-use-through-cua-driver.md` says: what the worker and the helper write to each other, and
//! [`Helper`], the worker's side. The helper itself is the `computer-helper` crate, which only the daemon links, since
//! it links Cua Driver.

mod helper;
mod lines;

pub use helper::{Failed, Helper, Limits};
pub use lines::{Action, Answer, Element, Png, ScrollDirection, Spot, Started, WindowId, read_line, write_line};

/// The daemon's mode that runs as a chat's helper, which its worker starts it in.
pub const HELPER_MODE: &str = "computer-helper";

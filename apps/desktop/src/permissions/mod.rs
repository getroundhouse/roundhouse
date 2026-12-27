//! A Mac shows the Dock's badge only once notifications are allowed with badges, so the app asks for those once
//! notifications are allowed.

mod permission;
mod standings;
mod system;

pub(crate) use permission::{Badges, HAS_PERMISSIONS};
pub use permission::{Permission, Standing};
pub(crate) use standings::{ask_for_badges, ask_unless_allowed, fix, observe_in_app, read, standing};
pub(crate) use system::{System, background_off, check_on_close, open_login_items};
#[cfg(any(test, feature = "testing"))]
pub use system::{asked_for, opened_for, read_again, set_standing};

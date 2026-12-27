//! An app given no system, such as one a picture is made of, asks the system nothing.

#[cfg(any(test, feature = "testing"))]
mod fake;
mod given;
#[cfg(target_os = "macos")]
mod mac;
mod none;
#[cfg(target_os = "macos")]
mod notifications;

#[cfg(any(test, feature = "testing"))]
pub use fake::{asked_for, opened_for, opened_for_agents, read_again, set_standing};
pub(crate) use given::{System, background_off, check_on_close, open_for_agents, open_login_items};
pub(super) use given::{ask, ask_for_badges, open_settings, read};

//! Installing a hub as a service, as `docs/decisions/hub-package.md` says.

mod as_user;
mod installing;
mod manager;
mod placing;
mod service_user;

pub(crate) use as_user::print_running;
pub(crate) use installing::{install, uninstall};
pub(crate) use placing::place;

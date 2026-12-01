//! Installing a hub as a service, as `docs/decisions/hub-package.md` says.

mod installing;
mod manager;
mod placing;
mod service_user;

pub(crate) use installing::{install, uninstall};
pub(crate) use placing::place;

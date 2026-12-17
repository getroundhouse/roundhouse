//! A window's readings. The open card samples the hub without sending it any traffic.
//! Path changes wake the card. Steady traffic needs no extra frames once the first rates and CPU reading arrive.

pub(crate) mod card;
mod charts;
pub(crate) mod connection;
pub(crate) mod history;
pub(crate) mod metrics;
mod opening;
mod placement;
pub(crate) mod popover;
mod readings;
mod route;
pub(crate) mod usage;

pub use card::{Location, panel, show, toggle};
pub use opening::setting;
pub use route::Destination;

//! A window's readings. The open card samples the hub without sending it any traffic.
//! After the first transfer rates and CPU reading, only ordinary redraws show new samples.

pub(crate) mod card;
mod charts;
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

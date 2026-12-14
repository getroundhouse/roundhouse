//! A window's readings. The open card samples the hub without sending it any traffic.
//! Only ordinary redraws show new samples, so a quiet window still sleeps.

pub(crate) mod card;
mod charts;
pub(crate) mod history;
pub(crate) mod metrics;
mod opening;
mod placement;
pub(crate) mod popover;
mod readings;
pub(crate) mod usage;

pub use card::{Location, panel, show};
pub use opening::setting;

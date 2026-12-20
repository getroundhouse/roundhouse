//! A hub shares named providers. A project chooses how to use each one.
mod hub;
mod lists;
mod overlays;
mod project;
mod view;

pub(super) use view::View;
pub use view::{ProviderView, machine_providers};
use view::{back, button, heading, hint, input, muted, select, setting, status, title};

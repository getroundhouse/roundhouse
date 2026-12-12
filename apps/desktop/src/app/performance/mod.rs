//! The meter only draws when the window does. Even a visible graph must let an idle window sleep.

mod card;
mod graph;
mod history;
mod placement;
mod usage;

pub(super) use card::{panel, toggle};

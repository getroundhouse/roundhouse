//! The meter only draws when the window does. Even a visible graph must let an idle window sleep.

mod card;
mod graph;
mod history;

pub(super) use card::{panel, toggle};

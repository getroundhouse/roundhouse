//! The station named by a workspace, its card and the map drawn in the card.

mod catalog;
mod map;
mod open;
mod view;

pub use catalog::Station;
pub(crate) use map::land;
pub(crate) use view::{Journey, back, country, station_card, train, wikipedia};

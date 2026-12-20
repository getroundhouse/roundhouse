//! Settings lists and tables. A row can open a page or leave actions to its controls.

mod builds;
mod connections;
mod record;
mod selection;
mod tables;

pub use builds::{build_rows, image_actions};
pub use connections::ProviderSet;
pub use selection::{LoginSet, login_rows, provider_rows};
pub use tables::machine_table;

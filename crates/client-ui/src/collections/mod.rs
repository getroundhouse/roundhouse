//! Rows and tables shared by Settings and its dialogs.
pub mod account_row;
mod cells;
mod logins;
mod machines;
mod providers;

pub(crate) use cells::frame;
pub use cells::preferences;
pub use logins::{Login, hub_logins};
pub use machines::{Machine, machine_table};
pub use providers::{Connection, connections};

//! Project settings follow the named provider. Its declaration determines which pages make sense.
mod builds;
mod history;
mod providers;
mod scripts;
mod sizing;

use providers::Machine;
pub(crate) use providers::Opened;
pub(super) use providers::page;

//! What an app keeps on its device rather than on a hub, as `docs/principles/state.md` says. The app says where.

mod choice;
mod preferences;
mod saving;

pub use choice::Choice;
pub use preferences::{LongLines, Preferences};
pub use saving::{NotKept, Saver, read_json, write_json};

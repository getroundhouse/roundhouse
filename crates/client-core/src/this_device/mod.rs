//! What an app keeps on the device it runs on, and not on a hub, as `docs/principles/state.md` says: its preferences,
//! what saves them and its settings, and whether something that needs a model downloaded is on, which both apps' settings
//! hold. The app says where, and what to say of what couldn't be read or saved.

mod choice;
mod preferences;
mod saving;

pub use choice::Choice;
pub use preferences::Preferences;
pub use saving::{NotKept, Saver, read_json, write_json};

//! The saved scale and per-model speeds, with separate previews for a new workspace and the current chat.
mod assign;
mod catalog;
mod changes;
mod editor;
#[cfg(feature = "testing")]
mod examples;
#[cfg(feature = "testing")]
pub use examples::Example;
mod length;
mod levels;
mod menus;
mod page;
mod rows;
mod speeds;
#[cfg(test)]
mod tests;

pub(super) use changes::Assignment;
use editor::Page;
pub use editor::{Editor, Preview, SavePreferences};

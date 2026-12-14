mod account_row;
mod agents;
mod dictation_row;
mod field;
mod general;
mod git;
mod lists;
mod machines;
mod notifications;
mod panel;
mod permission_row;
mod permissions;
mod project;
mod providers;
mod redraw;
mod rows;
mod sidebar;
mod speech_row;
/// The stand-in listens on a Unix socket.
#[cfg(all(test, unix))]
mod stand_in_hub;
#[cfg(test)]
mod tests;
mod tool_servers;
mod voice;

mod settings_view;
pub(crate) use settings_view::{Asking, FIND_KEY, KEY_CONTEXT, OfHub, PageId, page};
use settings_view::{Body, Control, Page, Section, Setting, Within};
#[cfg(test)]
use settings_view::{found, sections, shown};

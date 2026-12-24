mod account_row;
mod agents;
mod archive;
mod dictation_row;
mod field;
mod general;
mod git;
mod hub_lists;
mod layout;
mod lists;
mod login_timing;
mod machine_info;
mod machines;
mod models;
pub(crate) use models::ModelPage;
mod navigation;
mod notifications;
mod panel;
mod permission_row;
mod permissions;
mod project;
mod workspace_scripts;
pub(crate) use project::ProjectAction;
mod provider_rows;
mod providers;
mod redraw;
mod rename;
mod rows;
mod sidebar;
mod speech_row;
/// The stand-in listens on a Unix socket.
#[cfg(all(test, unix))]
mod stand_in_hub;
#[cfg(test)]
mod tests;
mod tool_servers;
mod updates;
pub(crate) use updates::Releases;
mod voice;

mod settings_view;
use rows::{Control, Setting};
pub(crate) use settings_view::{Asking, FIND_KEY, KEY_CONTEXT, OfHub, PageId, page};
use settings_view::{Body, Page, Section, Within};
#[cfg(test)]
use settings_view::{found, sections, shown};

pub mod screens;

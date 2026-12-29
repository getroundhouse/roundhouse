use client_ui::collections::account_row;
mod agents;
mod archive;
mod computer_access;
mod copyable;
mod credentials;
mod dictation_row;
mod field;
mod general;
mod git;
mod hub_lists;
mod hub_permissions;
mod layout;
mod lists;
mod login_timing;
mod machine_info;
mod machines;
mod models;
pub(crate) use models::ModelPage;
mod navigation;
mod notifications;
mod pages;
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
mod roundhouse_link;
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
pub(crate) use pages::PageId;
use pages::{Body, Page, Section};
#[cfg(test)]
use pages::{found, shown};
use rows::{Control, Setting};
use settings_view::Within;
#[cfg(test)]
use settings_view::sections;
pub(crate) use settings_view::{Asking, FIND_KEY, KEY_CONTEXT, OfHub, page};

pub mod screens;

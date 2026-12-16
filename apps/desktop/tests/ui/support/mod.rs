#![cfg(test)]

mod asked;
mod attachments;
mod chats;
mod click;
mod client_key;
mod daemons;
mod dialogs;
mod diff;
mod direct;
mod drawn;
mod files;
mod frozen;
mod hover;
mod hub;
mod hub_ahead;
mod labels;
/// For the dictation tests and the gallery, which run only on a Mac.
#[cfg(target_os = "macos")]
pub(crate) mod made_up_model;
mod motion;
mod new_workspace;
mod order;
mod projects;
mod quitting;
mod shown;
mod stand_in;
mod stopping;
mod terminal;
mod test_daemon;
mod tool_servers;
mod ui;
mod workspaces;

pub(crate) use asked::id;
pub(crate) use click::{click, under_the_middle_of, under_the_point};
pub(crate) use daemons::{daemon_for_tests, hub_environment, stand_in_hub};
pub(crate) use diff::{BASE_COMMIT, Diff, open_on_changes, sidebar_loaded};
#[cfg(target_os = "macos")]
pub(crate) use direct::direct_source_as;
pub(crate) use direct::{
    CLAUDE_STARTS_WITH, direct_source, hub_source, one_chat, open_on_the_chat, scripted_workspace,
};
pub(crate) use drawn::scrollbar_thumb_is_painted;
pub(crate) use files::files_holding;
pub(crate) use hub::{SERVICE, install_a_service};
#[cfg(target_os = "macos")]
pub(crate) use labels::first_labelled_in;
#[cfg(target_os = "macos")]
pub(crate) use labels::menu_item;
#[cfg(not(target_os = "macos"))]
pub(crate) use labels::open_menu_item;
pub(crate) use labels::{MENU, click_menu_item, labelled};
pub(crate) use order::{
    MORE_THAN_FIT, after_every_workspace, archive_elsewhere, order, three_workspaces_on_a_hub, top, wait_out_setup,
    worked_in,
};
pub(crate) use projects::{project_row, two_projects_hub, with_a_chat};
pub(crate) use stand_in::StandInHub;
pub(crate) use terminal::{Cells, in_window};
pub(crate) use test_daemon::{TestDaemon, commit_settings, git};
pub(crate) use tool_servers::{SentBack, Serving, redirect_of};
pub(crate) use ui::{TIMEOUT, Ui, wait_until};
pub(crate) use workspaces::{home_row, pencil, sidebar_row};

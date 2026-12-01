//! What the tests share: a running stack, and a window to drive.

#![cfg(test)]

mod asked;
mod attachments;
mod chats;
mod click;
mod daemons;
mod dialogs;
mod diff;
mod drawn;
mod fake;
mod files;
mod frozen;
mod gate;
mod held;
mod hover;
mod hub;
mod hub_ahead;
mod labels;
/// For dictation, which only a Mac hears.
#[cfg(target_os = "macos")]
pub(crate) mod made_up_model;
mod motion;
mod new_workspace;
mod order;
mod projects;
mod quitting;
mod shown;
mod stand_in;
mod stand_in_gh;
mod stand_in_github;
mod stopping;
mod terminal;
mod tool_servers;
mod workspaces;

pub(crate) use asked::id;
pub(crate) use click::{click, under_the_middle_of, under_the_point};
pub(crate) use daemons::{binaries, hub_environment};
pub(crate) use diff::{Diff, sidebar_loaded};
pub(crate) use drawn::scrollbar_thumb_is_painted;
pub(crate) use fake::{FakeHub, one_chat, open_on_the_chat};
pub(crate) use files::files_holding;
pub(crate) use frozen::Frozen;
pub(crate) use gate::Gate;
pub(crate) use held::Held;
pub(crate) use hub::{SERVICE, install_a_service};
pub(crate) use labels::{MENU, click_menu_item, labelled};

/// For the gallery, which only a Mac draws.
#[cfg(target_os = "macos")]
pub(crate) use fake::hub_source;
#[cfg(target_os = "macos")]
pub(crate) use labels::first_labelled_in;
#[cfg(target_os = "macos")]
pub(crate) use labels::menu_item;
/// For the menus the app draws off the Mac.
#[cfg(not(target_os = "macos"))]
pub(crate) use labels::open_menu_item;
pub(crate) use order::{
    MORE_THAN_FIT, after_every_workspace, archive_elsewhere, order, three_workspaces, three_workspaces_on_a_fake_hub,
    top, wait_out_setup, worked_in,
};
pub(crate) use projects::{open_on_the_world, project_row, two_projects_world, with_a_chat};
pub(crate) use stand_in::StandInHub;
pub(crate) use terminal::{Cells, in_window};
pub(crate) use tool_servers::{SentBack, Serving, redirect_of, renewing_often};
pub(crate) use workspaces::{home_row, pencil, sidebar_row};

mod stack;
pub(crate) use stack::{CLAUDE_STARTS_WITH, Stack, TIMEOUT, Ui, commit_settings, git, wait_until};

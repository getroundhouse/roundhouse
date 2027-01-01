#![cfg(test)]

mod asked;
mod attachments;
mod chats;
mod click;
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
mod motion;
mod new_workspace;
mod order;
mod projects;
mod prompts;
mod proposing;
mod quitting;
mod shown;
mod stand_in;
mod stopping;
mod test_daemon;
mod tool_servers;
mod ui;
mod workspaces;

pub(crate) use asked::id;
pub(crate) use click::{click, under_the_middle_of, under_the_point};
pub(crate) use daemons::{daemon_for_tests, hub_environment, stand_in_hub};
#[cfg(target_os = "macos")]
pub(crate) use desktop_scenes::support::made_up_model;
#[cfg(not(target_os = "macos"))]
pub(crate) use desktop_scenes::support::open_menu_item;
pub(crate) use desktop_scenes::support::{
    Cells, MENU, SERVICE, hub_source, in_window, install_a_service, sidebar_loaded,
};
pub(crate) use diff::{BASE_COMMIT, Diff, open_on_changes};
#[cfg(unix)]
pub(crate) use direct::direct_source_as;
pub(crate) use direct::{CLAUDE_STARTS_WITH, ClientDir, direct_source, one_chat, open_on_the_chat, scripted_workspace};
pub(crate) use drawn::scrollbar_thumb_is_painted;
pub(crate) use files::files_holding;
pub(crate) use labels::labelled;
pub(crate) use order::{
    MORE_THAN_FIT, after_every_workspace, archive_elsewhere, order, three_workspaces_on_a_hub, top, wait_out_setup,
    worked_in,
};
pub(crate) use projects::{project_row, two_projects_hub, with_a_chat};
pub(crate) use prompts::{ask_in_chat, call_in_chat, finished_reply, last_event, queued_prompt, wait_for_turn_idle};
pub(crate) use proposing::{a_proposal, proposing};
pub(crate) use quitting::quits;
pub(crate) use stand_in::StandInHub;
pub(crate) use test_daemon::{TestDaemon, commit_settings, git};
pub(crate) use tool_servers::{SentBack, Serving, redirect_of};
pub(crate) use ui::{TIMEOUT, Ui, wait_until};
pub(crate) use workspaces::{home_row, pencil, sidebar_row};

mod add_project;
mod archive_failures;
mod archived;
mod build_line;
pub(crate) mod client_key;
mod comment_recovery;
mod connection_screen;
mod corner;
pub(crate) mod device_name;
mod drafts;
mod failure;
mod focus;
mod home;
mod hub_source;
pub(crate) mod hubs;
mod keeping_workers;
mod linking;
mod menu_button;
mod notifying;
pub(crate) mod pairing;
mod palette;
mod performance;
mod presentation;
mod progress;
mod project_archive;
mod pull_requests;
mod quit_question;
mod quitting;
mod reading;
mod records;
mod remote_failed;
mod restarts;
pub(crate) mod saved_hubs;
mod selecting;
mod selection;
mod settings;
pub(crate) mod share_hub;
mod shortcuts;
mod stopped_hub;
mod this_hub;
mod title_bar;
mod toasts;
mod update_handoff;
mod updating_hub;
mod view;
mod window_buttons;
mod workspaces;

pub(crate) use build_line::ServiceUpdate;
pub use build_line::{BuildLine, Updating};
pub use client_dial::PairedHub;
#[cfg(any(test, feature = "testing"))]
pub use device_name::the_device_name_is;
pub use failure::{ConnectionFailure, StoppedHub, Unconnected};
pub use hub_source::{HubSource, Stopped};
pub(crate) use notifying::clicked as notification_clicked;
pub(crate) use palette::open_shortcuts;
pub use progress::ConnectionStage;
pub(crate) use progress::{HubSignal, Installed};
pub use quitting::Quitting;
#[cfg(any(test, feature = "testing"))]
pub use quitting::native_quit;
pub(crate) use quitting::{clear_rrpc_cutoff, quit, quit_for_good, wait_for_saves, watch_quit};
pub use restarts::UpdateQuestion;
pub(crate) use title_bar::TOP_STRIP;
pub use title_bar::TitleBar;
#[cfg(any(test, feature = "testing"))]
pub use title_bar::the_title_bar_is;

#[cfg(test)]
mod tests;

mod app_view;
#[cfg(any(test, feature = "testing"))]
pub use app_view::SOUNDS_APART;
pub(crate) use app_view::wrapped_step;
pub use app_view::{AppView, Linking};
pub(crate) use this_hub::can_stop_local_hub;

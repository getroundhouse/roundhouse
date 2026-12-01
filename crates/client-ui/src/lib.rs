//! What every app draws of a hub's workspaces and chats, other than a chat's transcript, which is `transcript`'s.

#![warn(clippy::wildcard_enum_match_arm)]

mod composer_tray;
pub mod dictation_model;
pub mod dictation_status;
mod model_lookup;
mod model_picker;
mod needs_updating;
pub mod plan_mode;
mod signal;
mod status_box;
mod workspace_menu;

pub use composer_tray::{StepsTrayState, TRAY_ROWS_MOST_HEIGHT, composer_tray, steps_tray};
pub use model_lookup::FollowedModels;
pub use model_picker::{Picked, model_label, model_picker};
pub use needs_updating::{NeedsUpdating, needs_updating};
pub use signal::{chat_signal, mark_row, recorded_work, sign, work, work_not_known, workspace_signal};
pub use status_box::{Action, StatusBox, Tone};
pub use workspace_menu::{Choose, WorkspaceMenu, marking_and_renaming};

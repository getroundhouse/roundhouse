//! Nothing here knows a hub, chat or question. It's a separate crate because the desktop app and `client-transcript`
//! both attach it, and `client-transcript` can't depend on the app.

#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod about;
mod controls;
mod dictating;
mod elsewhere;
mod field;
mod fine_line;
mod holding;
pub mod inputs;
mod keeping;
mod keyboard;
mod keys;
mod logged;
mod pending;
mod place;
mod recording;
mod source;
mod text;
mod view;

pub use about::{About, Within};
pub use controls::{CANCEL, STOP};
pub use dictating::{NOTHING_HEARD, allow_the_microphone};
pub use dictation::{Hint, Hints};
#[cfg(any(test, feature = "testing"))]
pub use elsewhere::{
    COPIED_ELSEWHERE, clipboard_elsewhere, clipboard_put_back, copy_elsewhere, floats_apart, focus_another_app,
    hold_right_command, inserted_elsewhere, microphone_disconnected_elsewhere, paste_into_other_apps,
    press_another_key, watching_other_apps,
};
pub use elsewhere::{REACHES_OTHER_APPS, RIGHT_COMMAND_DICTATES_AFTER, Strip, dictate_elsewhere, watch_other_apps};
#[cfg(target_os = "macos")]
pub use elsewhere::{accessibility, ask_for_accessibility};
pub use field::{Event, Field};
pub use holding::{SPACE_DICTATES_AFTER, SPACE_LISTENS_AFTER, SPACE_TALKS_AFTER};
pub use keeping::{How, InsertedBy, Keeping, Said, Sent, Taken};
#[cfg(target_os = "macos")]
pub use keyboard::monitoring::input_monitoring;
#[cfg(target_os = "macos")]
pub use keyboard::system::ask_to_monitor_input;
pub use keyboard::watch_keyboard;
#[cfg(any(test, feature = "testing"))]
pub use keyboard::{asked_to_see_the_keyboard, hide_the_keyboard, hold_space_down};
pub use keys::{CancelDictation, HOLD_TO_DICTATE_KEY, HoldToDictate, bind_keys, window_activation_changed};
pub use pending::Pending;
pub use place::Place;
pub use sound::InputDevice;
pub use source::{Listening, Source, finish, install, unavailable};
#[cfg(any(test, feature = "testing"))]
pub use source::{hear, lose_the_microphone, quiets_while_dictating};
pub use view::LIVE_LINE;

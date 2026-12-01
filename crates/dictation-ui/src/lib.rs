//! Dictation attached to an existing text field. The app supplies recordings from its model and keeps its settings;
//! each attachment owns its recording, tentative words and cancellation snapshot. Final words emit the input's usual
//! change event, so the host saves them as typing. Hosts attach it with [`Field::attach`], enable only visible
//! targets, draw the optional live line and microphone, and keep their own submission actions, which [`Pending`] holds
//! until the last words are in for a host with more than one. Holding the right Command key dictates into another app's
//! field the same way, once the app turns it on with [`dictate_elsewhere`]. Nothing here knows a hub, chat or question.
//! It's a crate of its own because the desktop app and `transcript` both attach it, and `transcript` can't depend on
//! the app.

#![warn(clippy::wildcard_enum_match_arm)]

mod about;
mod controls;
mod dictating;
mod elsewhere;
mod field;
mod fine_line;
mod holding;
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
    hold_right_command, inserted_elsewhere, paste_into_other_apps, press_another_key, watching_other_apps,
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
pub use source::{Listening, Source, install, unavailable};
#[cfg(any(test, feature = "testing"))]
pub use source::{hear, quiets_while_dictating};
pub use view::LIVE_LINE;

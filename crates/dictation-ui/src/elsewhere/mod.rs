//! Dictating into another app's field, such as Slack's or a browser's, by holding the right Command key there, as
//! `docs/spec/chats.md` says: the keys heard anywhere, what holding the key has under way, and putting what was said
//! in. Nothing here knows whether the person chose it: the app turns it on.

mod held;
mod inserting;
mod other_apps;
mod placing;
mod strip;
mod system;
mod underway;

pub use held::RIGHT_COMMAND_DICTATES_AFTER;
#[cfg(any(test, feature = "testing"))]
pub use other_apps::{
    COPIED_ELSEWHERE, clipboard_elsewhere, clipboard_put_back, copy_elsewhere, floats_apart, focus_another_app,
    hold_right_command, inserted_elsewhere, paste_into_other_apps, press_another_key, watching_other_apps,
};
pub use other_apps::{REACHES_OTHER_APPS, watch_other_apps};
pub use strip::Strip;
#[cfg(target_os = "macos")]
pub use system::{accessibility, ask_for_accessibility};
pub use underway::dictate_elsewhere;
pub(crate) use underway::end;
#[cfg(any(test, feature = "testing"))]
pub(crate) use underway::recording;

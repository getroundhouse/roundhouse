//! The keys that move the caret to the first line and the last, as gpui-kit's editor binds them on each system, for a
//! test to press.

pub const TO_THE_FIRST_LINE: &str = if cfg!(target_os = "macos") { "cmd-up" } else { "ctrl-home" };
pub const TO_THE_LAST_LINE: &str = if cfg!(target_os = "macos") { "cmd-down" } else { "ctrl-end" };

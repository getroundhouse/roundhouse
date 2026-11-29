//! The app's item in the menu bar, which shows this machine's hub, and keeps the app running once its window has gone,
//! while the person has it keep running there, as `docs/spec/menus.md` says. Closing the window, Cmd-Q and the app
//! menu's Quit then send the window there, and only the item's Quit quits. What the item lists is worked out as plain
//! values, in `entries`, and the system's menu bar only draws them, in `system`.

mod choosing;
mod entries;
mod keeping;
mod system;
#[cfg(test)]
mod tests;

pub use entries::{Choice, Entry};
pub(crate) use keeping::{Closing, closing, come_back, keeps_running, leave, start};
#[cfg(any(test, feature = "testing"))]
pub use keeping::{in_the_menu_bar, keep_running_without_an_item, shown, use_the_item};
pub(crate) use system::{SETTING, SETTING_DOES, SHOWS, bring_back_running};

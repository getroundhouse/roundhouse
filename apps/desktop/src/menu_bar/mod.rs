mod choosing;
mod entries;
mod keeping;
mod system;
#[cfg(test)]
mod tests;

pub use entries::{Choice, Entry};
pub(crate) use keeping::{Closing, away, closing, come_back, keeps_running, leave, observe, start};
#[cfg(any(test, feature = "testing"))]
pub use keeping::{in_the_menu_bar, keep_running_without_an_item, shown, use_the_item};
pub(crate) use system::{SETTING, SETTING_DOES, SHOWS, bring_back_running};

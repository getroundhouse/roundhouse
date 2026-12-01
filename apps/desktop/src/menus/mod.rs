//! Each item is an action, so the key bound to it shows beside it. macOS's menu bar and the menus the app draws
//! elsewhere both come from here, so they can't drift apart.

mod drawn;
#[cfg(test)]
mod tests;

pub(crate) use drawn::popup;

mod system_menu;
#[cfg(test)]
use system_menu::menus;
pub(crate) use system_menu::{Says, System, set, show};

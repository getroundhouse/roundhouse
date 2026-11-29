//! The item in Windows' system tray, whose icon and menu are Windows' own, through the Win32 API, and the window
//! leaving for the tray and coming back.

mod hiding;
mod item;
mod menu;

pub(in super::super) use hiding::Hiding;
pub(in super::super) use item::Item;
pub(crate) use item::{SETTING, SETTING_DOES, SHOWS, bring_back_running};

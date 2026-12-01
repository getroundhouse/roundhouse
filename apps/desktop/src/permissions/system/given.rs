use std::collections::HashMap;

use gpui_kit::{App, Global, Task};

#[cfg(target_os = "macos")]
use super::mac as machines;
#[cfg(not(target_os = "macos"))]
use super::none as machines;
use super::none;
use crate::permissions::{Badges, Permission, Standing};

#[derive(Clone, Copy)]
pub(crate) struct System {
    pub(super) read: fn(&mut App) -> Task<HashMap<Permission, Standing>>,
    pub(super) ask: fn(Permission, &mut App) -> Task<()>,
    pub(super) open_settings: fn(Permission, &mut App),
    pub(super) ask_for_badges: fn(&mut App) -> Task<Badges>,
}

impl Global for System {}

impl System {
    pub(crate) const THIS_MACHINES: Self = Self {
        read: machines::read,
        ask: machines::ask,
        open_settings: machines::open_settings,
        ask_for_badges: machines::ask_for_badges,
    };

    const NONE: Self = Self {
        read: none::read,
        ask: none::ask,
        open_settings: none::open_settings,
        ask_for_badges: none::ask_for_badges,
    };

    fn of(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::NONE)
    }
}

pub(in crate::permissions) fn read(cx: &mut App) -> Task<HashMap<Permission, Standing>> {
    (System::of(cx).read)(cx)
}

pub(in crate::permissions) fn ask(permission: Permission, cx: &mut App) -> Task<()> {
    (System::of(cx).ask)(permission, cx)
}

pub(in crate::permissions) fn open_settings(permission: Permission, cx: &mut App) {
    (System::of(cx).open_settings)(permission, cx);
}

pub(in crate::permissions) fn ask_for_badges(cx: &mut App) -> Task<Badges> {
    (System::of(cx).ask_for_badges)(cx)
}

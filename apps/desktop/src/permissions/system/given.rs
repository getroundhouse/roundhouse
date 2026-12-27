use std::collections::HashMap;

use gpui_kit::{App, Global, Task};

#[cfg(target_os = "macos")]
use super::mac as machines;
#[cfg(not(target_os = "macos"))]
use super::none as machines;
use super::none;
use crate::permissions::{AgentPermission, Badges, ListedApp, Permission, Standing};

#[derive(Clone, Copy)]
pub(crate) struct System {
    pub(super) background_off: Option<fn(&mut App) -> Task<bool>>,
    pub(super) read: fn(&mut App) -> Task<HashMap<Permission, Standing>>,
    pub(super) ask: fn(Permission, &mut App) -> Task<()>,
    pub(super) open_settings: fn(Permission, &mut App),
    pub(super) open_for_agents: fn(AgentPermission, ListedApp, &mut App),
    pub(super) ask_for_badges: fn(&mut App) -> Task<Badges>,
}

impl Global for System {}

impl System {
    const NONE: Self = Self {
        background_off: none::BACKGROUND_OFF,
        read: none::read,
        ask: none::ask,
        open_settings: none::open_settings,
        open_for_agents: none::open_for_agents,
        ask_for_badges: none::ask_for_badges,
    };
    pub(crate) const THIS_MACHINES: Self = Self {
        background_off: machines::BACKGROUND_OFF,
        read: machines::read,
        ask: machines::ask,
        open_settings: machines::open_settings,
        open_for_agents: machines::open_for_agents,
        ask_for_badges: machines::ask_for_badges,
    };

    fn of(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::NONE)
    }
}

/// A quit from the menu bar can come without the window ever returning to the front.
pub(crate) fn background_off(cx: &mut App) -> Task<bool> {
    System::of(cx).background_off.map_or_else(|| Task::ready(false), |read| read(cx))
}

pub(crate) fn open_login_items(cx: &mut App) {
    open_settings(Permission::Background, cx);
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

/// Opens the place in System Settings where `app` is allowed it on this Mac.
pub(crate) fn open_for_agents(permission: AgentPermission, app: ListedApp, cx: &mut App) {
    (System::of(cx).open_for_agents)(permission, app, cx);
}

pub(in crate::permissions) fn ask_for_badges(cx: &mut App) -> Task<Badges> {
    (System::of(cx).ask_for_badges)(cx)
}

/// The Mac's native close must wait for the same permission check as Quit.
pub(crate) fn check_on_close(cx: &App) -> bool {
    System::of(cx).background_off.is_some()
}

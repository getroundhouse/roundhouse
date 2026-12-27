use std::collections::HashMap;

use gpui_kit::{App, Task};

use super::super::{AgentPermission, Badges, ListedApp, Permission, Standing};

/// Only macOS has the switch for background activity.
pub(in crate::permissions) const BACKGROUND_OFF: Option<fn(&mut App) -> Task<bool>> = None;

pub(in crate::permissions) fn read(_: &mut App) -> Task<HashMap<Permission, Standing>> {
    Task::ready(Permission::ALL.into_iter().map(|permission| (permission, Standing::Unknown)).collect())
}

pub(in crate::permissions) fn ask(_: Permission, _: &mut App) -> Task<()> {
    Task::ready(())
}

pub(in crate::permissions) fn open_settings(_: Permission, _: &mut App) {}

pub(in crate::permissions) fn open_for_agents(_: AgentPermission, _: ListedApp, _: &mut App) {}

pub(in crate::permissions) fn ask_for_badges(_: &mut App) -> Task<Badges> {
    Task::ready(Badges::Settled)
}

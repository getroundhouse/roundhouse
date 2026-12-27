//! Every permission is unknown until the test says how it stands.

use std::collections::HashMap;

use gpui_kit::{App, Global, Task};

use super::System;
use crate::permissions::{AgentPermission, Badges, ListedApp, Permission, Standing};

#[derive(Default)]
struct Said {
    standings: HashMap<Permission, Standing>,
    asked: Vec<Permission>,
    opened: Vec<Permission>,
    opened_for_agents: Vec<(AgentPermission, ListedApp)>,
}

impl Global for Said {}

/// The app asks this in place of any other system from the first time it's called.
fn said(cx: &mut App) -> &mut Said {
    if !cx.has_global::<Said>() {
        cx.set_global(System {
            background_off: Some(background_off),
            read,
            ask,
            open_settings,
            open_for_agents,
            ask_for_badges,
        });
    }
    cx.default_global::<Said>()
}

pub fn set_standing(permission: Permission, standing: Standing, cx: &mut App) {
    said(cx).standings.insert(permission, standing);
}

pub fn read_again(cx: &mut App) {
    crate::permissions::read(cx);
}

pub fn asked_for(cx: &App) -> Vec<Permission> {
    cx.try_global::<Said>().map_or_else(Vec::new, |said| said.asked.clone())
}

pub fn opened_for(cx: &App) -> Vec<Permission> {
    cx.try_global::<Said>().map_or_else(Vec::new, |said| said.opened.clone())
}

pub fn opened_for_agents(cx: &App) -> Vec<(AgentPermission, ListedApp)> {
    cx.try_global::<Said>().map_or_else(Vec::new, |said| said.opened_for_agents.clone())
}

fn background_off(cx: &mut App) -> Task<bool> {
    Task::ready(said(cx).standings.get(&Permission::Background) == Some(&Standing::Off))
}

fn read(cx: &mut App) -> Task<HashMap<Permission, Standing>> {
    let set = &said(cx).standings;
    let read = Permission::ALL.into_iter().map(|p| (p, set.get(&p).copied().unwrap_or(Standing::Unknown))).collect();
    Task::ready(read)
}

fn ask(permission: Permission, cx: &mut App) -> Task<()> {
    said(cx).asked.push(permission);
    Task::ready(())
}

fn open_settings(permission: Permission, cx: &mut App) {
    said(cx).opened.push(permission);
}

fn open_for_agents(permission: AgentPermission, app: ListedApp, cx: &mut App) {
    said(cx).opened_for_agents.push((permission, app));
}

fn ask_for_badges(_: &mut App) -> Task<Badges> {
    Task::ready(Badges::Settled)
}

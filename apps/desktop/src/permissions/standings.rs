//! Read when the app opens, when its window comes in front and while a Permissions page shows.

use std::collections::HashMap;

use gpui_kit::{App, Global, Subscription};

use super::{Badges, Permission, Standing, system};

#[derive(Default, PartialEq)]
struct Standings(HashMap<Permission, Standing>);

impl Global for Standings {}

/// A later visit supersedes a read still waiting for the system.
struct Reading {
    _task: gpui_kit::Task<()>,
}

impl Global for Reading {}

/// `None` before the first read has finished.
pub(crate) fn standing(permission: Permission, cx: &App) -> Option<Standing> {
    cx.try_global::<Standings>().and_then(|standings| standings.0.get(&permission).copied())
}

pub(crate) fn read(cx: &mut App) {
    if !super::HAS_PERMISSIONS {
        return;
    }
    let reading = system::read(cx);
    let task = cx.spawn(async move |cx| {
        let read = Standings(reading.await);
        cx.update(|cx| {
            if cx.try_global() != Some(&read) {
                cx.set_global(read);
                cx.refresh_windows();
            }
        });
    });
    cx.set_global(Reading { _task: task });
}

/// Has the system ask the person, if it hasn't, or opens System Settings where it's switched on, having first had the
/// app listed there.
pub(crate) fn fix(permission: Permission, cx: &mut App) {
    match standing(permission, cx) {
        Some(Standing::NotAsked) => {
            let answered = system::ask(permission, cx);
            cx.spawn(async move |cx| {
                answered.await;
                cx.update(read);
            })
            .detach();
        }
        Some(Standing::Off) => system::open_settings(permission, cx),
        Some(Standing::Allowed | Standing::Unknown) | None => {}
    }
}

/// Asks the system for the permission unless it's allowed already. Unlike `fix`, it never opens System Settings, which
/// only the person goes to.
pub(crate) fn ask_unless_allowed(permission: Permission, cx: &mut App) {
    if standing(permission, cx) == Some(Standing::Allowed) {
        return;
    }
    let answered = system::ask(permission, cx);
    cx.spawn(async move |cx| {
        answered.await;
        cx.update(read);
    })
    .detach();
}

pub(crate) fn observe_in_app(cx: &mut App, read: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Standings>(read)
}

/// Along with notifications, if they're allowed without it, which a Mac grants without asking the person.
pub(crate) fn ask_for_badges(cx: &mut App, answered: impl FnOnce(Badges, &mut App) + 'static) {
    let asking = system::ask_for_badges(cx);
    cx.spawn(async move |cx| {
        let badges = asking.await;
        cx.update(|cx| answered(badges, cx));
    })
    .detach();
}

//! They aren't settings, since they change as the app is used, and nobody has to be told they couldn't be saved.

use std::path::Path;
use std::sync::LazyLock;

use client_core::this_device::{LongLines, Preferences, SidebarPreferences};
use gpui_kit::{App, Context, Global, Subscription, Window};
use protocol::model::WorkspaceId;

use crate::app::AppView;
use crate::saving::saved_before_quitting;
use crate::window_place::Opens;

struct Kept(Preferences);

impl Global for Kept {}

/// Windows opened for a picture keep changes in memory only.
pub(crate) fn load(opens: Opens, data_dir: &Path, cx: &mut App) {
    if cx.has_global::<Kept>() {
        return;
    }
    if opens == Opens::InItsUsualPlace {
        cx.set_global(Kept(Preferences::in_memory()));
        return;
    }
    let failed = |e| tracing::warn!(name: "preferences.unkept", error = %e, "Couldn't keep the app's preferences");
    let mut preferences = Preferences::in_dir(data_dir, failed);
    crate::settings::get(cx).import_sidebar(&mut preferences);
    cx.set_global(Kept(preferences));
    saved_before_quitting(|Kept(preferences)| preferences.saved(), cx);
}

/// It may have been archived since.
pub(crate) fn last_workspace(hub: Option<&protocol::model::HubKey>, cx: &App) -> Option<WorkspaceId> {
    cx.try_global::<Kept>()?.0.last_workspace(hub).cloned()
}

pub(crate) fn left_on(hub: Option<&protocol::model::HubKey>, workspace: &WorkspaceId, cx: &mut App) {
    if cx.has_global::<Kept>() {
        cx.global_mut::<Kept>().0.left_on(hub, Some(workspace));
    }
}

impl AppView {
    pub(crate) fn sidebar_preferences<'a>(&self, cx: &'a App) -> &'a SidebarPreferences {
        static DEFAULT: LazyLock<SidebarPreferences> = LazyLock::new(SidebarPreferences::default);
        cx.try_global::<Kept>().and_then(|kept| kept.0.sidebar(self.hub.hub_key())).unwrap_or(&DEFAULT)
    }

    pub(crate) fn change_sidebar(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut SidebarPreferences)) {
        if cx.has_global::<Kept>() {
            cx.global_mut::<Kept>().0.change_sidebar(self.hub.hub_key(), change);
            cx.notify();
        }
    }
}

/// What a line of a file or a diff longer than its view does, in every file and diff.
pub(crate) fn long_lines(cx: &App) -> LongLines {
    cx.try_global::<Kept>().map_or_default(|Kept(preferences)| preferences.long_lines())
}

pub(crate) fn set_long_lines(long_lines: LongLines, cx: &mut App) {
    if cx.has_global::<Kept>() {
        cx.global_mut::<Kept>().0.set_long_lines(long_lines);
    }
}

/// Tells a view when a preference may have changed.
pub(crate) fn observe_in<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    changed: impl FnMut(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Kept>(window, changed)
}

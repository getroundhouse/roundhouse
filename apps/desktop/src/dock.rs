//! The Dock's badge still shows from another app once a notification has gone.

use gpui_kit::{App, Global};

use crate::permissions::Badges;

/// Only the app as it runs has one, so a test or a picture of the app leaves the Dock alone.
pub(crate) struct Tile;

impl Global for Tile {}

struct Shown(usize);

impl Global for Shown {}

#[derive(Default)]
struct Asked {
    /// It shows the badge, or never will.
    settled: bool,
    /// Whether it's being asked now, so another ask waits for it.
    asking: bool,
}

impl Global for Asked {}

/// The app's one window shows one hub at a time, so the badge is that hub's. A Mac is asked for the badge whenever
/// there's one to show, until it shows them.
pub(crate) fn show_badge(workspaces: usize, cx: &mut App) {
    if !cx.has_global::<Tile>() {
        cx.set_global(Shown(workspaces));
        return;
    }
    if cx.try_global::<Shown>().is_none_or(|shown| shown.0 != workspaces) {
        cx.set_global(Shown(workspaces));
        badge(workspaces);
    }
    if workspaces > 0 {
        make_sure_it_shows(cx);
    }
}

/// A Mac needs notifications before it shows a badge, and drops one it may not show. Until they're allowed, it's asked
/// again at the next look, since the person may allow them at any moment.
fn make_sure_it_shows(cx: &mut App) {
    let asked = cx.default_global::<Asked>();
    if asked.settled || asked.asking {
        return;
    }
    asked.asking = true;
    crate::permissions::ask_for_badges(cx, |badges, cx| {
        let asked = cx.default_global::<Asked>();
        asked.asking = false;
        asked.settled = badges != Badges::NotYet;
        if badges == Badges::Granted {
            badge(cx.try_global::<Shown>().map_or(0, |shown| shown.0));
        }
    });
}

#[cfg(any(test, feature = "testing"))]
pub fn says(cx: &App) -> usize {
    cx.try_global::<Shown>().map_or(0, |shown| shown.0)
}

#[cfg(target_os = "macos")]
fn badge(workspaces: usize) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    // AppKit is only for the main thread, which is where the app's views run, so this always has it.
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let label = (workspaces > 0).then(|| NSString::from_str(&workspaces.to_string()));
    NSApplication::sharedApplication(main).dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(not(target_os = "macos"))]
fn badge(_workspaces: usize) {}

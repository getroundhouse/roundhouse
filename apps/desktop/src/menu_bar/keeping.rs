//! Whether the app keeps running in the menu bar, as the setting says, the item it has there meanwhile, and the window
//! going there and coming back.

use gpui_kit::{App, BorrowAppContext as _, Global};
use protocol::client::HubStatus;

use super::entries::{Entry, Heard};
use super::{choosing, system};
use crate::settings;

/// What closing the window, Cmd-Q and Quit in the app's menu do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closing {
    Quits,
    /// The app keeps running in the menu bar, and only the item's Quit quits.
    KeepsRunning,
}

/// The app's place in the menu bar. Only the app as it runs has one, where the system has a menu bar for its item, so
/// a test or a picture of the app quits as it closes, unless the test has it keep running with no item.
struct MenuBar {
    /// What the item tells of what's done with it.
    heard: flume::Sender<Heard>,
    /// Whether it puts an item in the system's menu bar, which a test doesn't, since that would be the menu bar of the
    /// machine it runs on.
    adds_item: bool,
    /// Which build the app is, which says whether it keeps running in the menu bar until someone chooses, as
    /// `keeps_running` says.
    build: protocol::Build,
    /// Whether the app keeps running in the menu bar, as the setting says.
    kept: bool,
    item: Option<system::Item>,
    /// Whether the window has gone to the menu bar.
    away: bool,
    /// This machine's hub's status, as last read for the item, which it shows only while the app is connected to it.
    status: Option<HubStatus>,
    /// What the item last showed.
    shown: Vec<Entry>,
}

impl Global for MenuBar {}

/// Gives the app, which is `build`, its place in the menu bar, where the system has one for its item, which follows
/// the setting.
pub(crate) fn start(build: protocol::Build, cx: &mut App) {
    if system::SHOWS {
        start_with(true, build, cx);
    }
}

/// Has the app, which is `build`, keep running in the menu bar while the setting says, or as `keeps_running` says for
/// `build` while it says nothing, putting an item there if `adds_item`, and hear what's done with the item.
fn start_with(adds_item: bool, build: protocol::Build, cx: &mut App) {
    let (heard, hearing) = flume::unbounded();
    let bar =
        MenuBar { heard, adds_item, build, kept: false, item: None, away: false, status: None, shown: Vec::new() };
    cx.set_global(bar);
    follow_the_setting(cx);
    settings::observe_in_app(cx, follow_the_setting).detach();
    cx.spawn(async move |cx| {
        while let Ok(heard) = hearing.recv_async().await {
            cx.update(|cx| choosing::heard(heard, cx));
        }
    })
    .detach();
}

/// Puts the item in the menu bar as the setting is turned on, and takes it out as it's turned off.
fn follow_the_setting(cx: &mut App) {
    let kept = keeps_running(cx);
    let Some(bar) = cx.try_global::<MenuBar>() else { return };
    if bar.kept == kept {
        return;
    }
    let item = if kept && bar.adds_item { system::Item::add(bar.heard.clone()) } else { None };
    cx.update_global::<MenuBar, _>(|bar, _| {
        bar.kept = kept;
        bar.item = item;
    });
    choosing::show(cx);
}

/// Whether the app keeps running in the menu bar, as the setting says, or until someone chooses, as a release does, so
/// the hub shows without anyone finding the setting, and a build from a checkout doesn't, so closing its window quits
/// it, as `docs/spec/settings.md` says. Not until someone chooses where it has no place there.
pub(crate) fn keeps_running(cx: &App) -> bool {
    let build = cx.try_global::<MenuBar>().map(|bar| bar.build);
    kept(settings::get(cx).keep_in_menu_bar, build)
}

/// Whether the app keeps running in the menu bar, with the setting `chosen`, as `build`, or with no place there.
pub(super) fn kept(chosen: Option<bool>, build: Option<protocol::Build>) -> bool {
    chosen.unwrap_or_else(|| build.is_some_and(|build| build.stamped().is_some()))
}

/// What closing the window and quitting do now.
pub(crate) fn closing(cx: &App) -> Closing {
    if cx.try_global::<MenuBar>().is_some_and(|bar| bar.kept) { Closing::KeepsRunning } else { Closing::Quits }
}

/// Sends the window to the menu bar, taking the app out of the Dock and the app switcher, since the item is where it
/// is now.
pub(crate) fn leave(cx: &mut App) {
    let Some(bar) = cx.try_global::<MenuBar>() else { return };
    if bar.item.is_some() {
        system::leave_the_dock();
    }
    cx.update_global::<MenuBar, _>(|bar, _| bar.away = true);
}

/// Brings the window back from the menu bar, or to the front, as Open Roundhouse does, and before the app asks
/// something over it.
pub(crate) fn come_back(cx: &mut App) {
    if cx.try_global::<MenuBar>().is_some_and(|bar| bar.item.is_some()) {
        system::join_the_dock();
    }
    if cx.has_global::<MenuBar>() {
        cx.update_global::<MenuBar, _>(|bar, _| bar.away = false);
    }
    cx.activate(true);
}

/// This machine's hub's status, as last read for the item.
pub(super) fn status(cx: &App) -> Option<&HubStatus> {
    cx.try_global::<MenuBar>().and_then(|bar| bar.status.as_ref())
}

pub(super) fn set_status(status: Option<HubStatus>, cx: &mut App) {
    if cx.has_global::<MenuBar>() {
        cx.update_global::<MenuBar, _>(|bar, _| bar.status = status);
    }
}

/// Has the item show `entries`, if there's one, and keeps them.
pub(super) fn show(entries: Vec<Entry>, cx: &mut App) {
    if !cx.has_global::<MenuBar>() {
        return;
    }
    cx.update_global::<MenuBar, _>(|bar, _| {
        if let Some(item) = &bar.item {
            item.show(&entries);
        }
        bar.shown = entries;
    });
}

/// Has the app keep running in the menu bar while the setting says, as it does where it has an item there, but with no
/// item, since a test's would be in the menu bar of the machine it runs on. As a build from a checkout, which a test
/// is, so it keeps running only once the setting is turned on.
#[cfg(any(test, feature = "testing"))]
pub fn keep_running_without_an_item(cx: &mut App) {
    start_with(false, protocol::Build::UNSTAMPED, cx);
}

/// Whether the window has gone to the menu bar, for a test.
#[cfg(any(test, feature = "testing"))]
pub fn in_the_menu_bar(cx: &App) -> bool {
    cx.try_global::<MenuBar>().is_some_and(|bar| bar.away)
}

/// What the item last showed, for a test.
#[cfg(any(test, feature = "testing"))]
pub fn shown(cx: &App) -> Vec<Entry> {
    cx.try_global::<MenuBar>().map_or_else(Vec::new, |bar| bar.shown.clone())
}

/// Opens the item's menu, which reads the hub's status and shows it, or chooses `choice` in it, for a test.
#[cfg(any(test, feature = "testing"))]
pub fn use_the_item(choice: Option<super::Choice>, cx: &mut App) {
    choosing::heard(choice.map_or(Heard::Opening, Heard::Chose), cx);
}

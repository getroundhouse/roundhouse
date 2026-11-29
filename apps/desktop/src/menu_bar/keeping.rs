//! Whether the app keeps running in the menu bar, as the setting says, the item it has there meanwhile, and the window
//! going there and coming back.

use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};
use protocol::client::HubStatus;

use super::entries::{Entry, Heard, Reading};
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
    /// The data directory of this machine's hub, which the item is named for, so a second copy of the app opened on
    /// it can find this one.
    data_dir: PathBuf,
    /// Whether the app keeps running in the menu bar, as the setting says.
    kept: bool,
    item: Option<system::Item>,
    /// How the window leaves for the menu bar and comes back, which the item does for it.
    hiding: system::Hiding,
    /// Whether the window has gone to the menu bar.
    away: bool,
    status: Status,
    /// What the item last showed.
    shown: Vec<Entry>,
}

impl Global for MenuBar {}

/// This machine's hub's status, which the item's menu reads as it opens, and shows only while the app is connected to
/// the hub.
enum Status {
    /// Being read, as the menu opens.
    Reading,
    /// As last read: `None` before the menu first opens, and where there was no hub to read it from.
    Read(Option<HubStatus>),
}

/// Gives the app, which is `build`, on the hub in `data_dir`, its place in the menu bar, where the system has one for
/// its item, which follows the setting.
pub(crate) fn start(build: protocol::Build, data_dir: &Path, cx: &mut App) {
    if system::SHOWS {
        start_with(true, build, data_dir.to_path_buf(), cx);
    }
}

/// Has the app, which is `build`, keep running in the menu bar while the setting says, or as `keeps_running` says for
/// `build` while it says nothing, putting an item there if `adds_item`, and hear what's done with the item.
fn start_with(adds_item: bool, build: protocol::Build, data_dir: PathBuf, cx: &mut App) {
    let (heard, hearing) = flume::unbounded();
    let hiding = system::Hiding::of(cx);
    let status = Status::Read(None);
    let (item, shown) = (None, Vec::new());
    let bar = MenuBar { heard, adds_item, build, data_dir, kept: false, item, hiding, away: false, status, shown };
    cx.set_global(bar);
    follow_the_setting(cx);
    // The item goes as the app quits, so a copy of the app opened meanwhile on Windows opens, rather than asking this
    // one to bring its window back as it goes.
    cx.on_app_quit(|cx| {
        cx.update_global::<MenuBar, _>(|bar, _| bar.item = None);
        async {}
    })
    .detach();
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
    let item = if kept && bar.adds_item { system::Item::add(bar.heard.clone(), &bar.data_dir) } else { None };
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
        bar.hiding.leave(cx);
    }
    cx.update_global::<MenuBar, _>(|bar, _| bar.away = true);
}

/// Brings the window back from the menu bar, or to the front, as Open Roundhouse does, and before the app asks
/// something over it.
pub(crate) fn come_back(cx: &mut App) {
    if let Some(bar) = cx.try_global::<MenuBar>().filter(|bar| bar.item.is_some()) {
        bar.hiding.come_back(cx);
    }
    if cx.has_global::<MenuBar>() {
        cx.update_global::<MenuBar, _>(|bar, _| bar.away = false);
    }
    cx.activate(true);
}

/// This machine's hub's status, as last read for the item, and not while it's being read again.
pub(super) fn status(cx: &App) -> Option<&HubStatus> {
    match &cx.try_global::<MenuBar>()?.status {
        Status::Read(status) => status.as_ref(),
        Status::Reading => None,
    }
}

/// Has the item's menu read this machine's hub's status again, dropping what it read before.
pub(super) fn reading(cx: &mut App) {
    set_status(Status::Reading, cx);
}

/// Has the item's menu show `status`, as it has just been read.
pub(super) fn read(status: Option<HubStatus>, cx: &mut App) {
    set_status(Status::Read(status), cx);
}

fn set_status(status: Status, cx: &mut App) {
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
            let reading = match bar.status {
                Status::Reading => Reading::Underway,
                Status::Read(_) => Reading::Done,
            };
            item.show(&entries, reading);
        }
        bar.shown = entries;
    });
}

/// Has the app keep running in the menu bar while the setting says, as it does where it has an item there, but with no
/// item, since a test's would be in the menu bar of the machine it runs on. As a build from a checkout, which a test
/// is, so it keeps running only once the setting is turned on.
#[cfg(any(test, feature = "testing"))]
pub fn keep_running_without_an_item(cx: &mut App) {
    start_with(false, protocol::Build::UNSTAMPED, PathBuf::new(), cx);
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

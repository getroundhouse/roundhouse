use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription};
use protocol::client::HubStatus;

use super::entries::{Entry, Heard, Reading};
use super::{choosing, system};
use crate::app::UpdateTarget;
use crate::settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closing {
    Quits,
    /// The app keeps running in the menu bar, and only the item's Quit quits.
    KeepsRunning,
}

/// Only the app as it runs has one, so a test or a picture of the app quits as it closes.
struct MenuBar {
    heard: flume::Sender<Heard>,
    /// A test's doesn't, since it would be in the menu bar of the machine it runs on.
    adds_item: bool,
    build: protocol::Build,
    /// The item is named for it, so a second copy of the app opened on it can find this one.
    data_dir: PathBuf,
    kept: bool,
    item: Option<system::Item>,
    hiding: system::Hiding,
    away: bool,
    status: Status,
    shown: Vec<Entry>,
    offered: Option<UpdateTarget>,
}

impl Global for MenuBar {}

/// Read as the item's menu opens, and shown only while the app is connected to the hub.
enum Status {
    Reading,
    /// `None` before the menu first opens, and where there was no hub to read it from.
    Read(Option<HubStatus>),
}

pub(crate) fn start(build: protocol::Build, data_dir: &Path, cx: &mut App) {
    if system::SHOWS {
        start_with(true, build, data_dir.to_path_buf(), cx);
    }
}

fn start_with(adds_item: bool, build: protocol::Build, data_dir: PathBuf, cx: &mut App) {
    let (heard, hearing) = flume::unbounded();
    let hiding = system::Hiding::of(cx);
    let status = Status::Read(None);
    let (item, shown) = (None, Vec::new());
    let bar = MenuBar {
        heard,
        adds_item,
        build,
        data_dir,
        kept: false,
        item,
        hiding,
        away: false,
        status,
        shown,
        offered: None,
    };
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

/// Until someone chooses, a release keeps running, so the hub shows without anyone finding the setting, and a build
/// from a checkout doesn't, so closing its window quits it, as `docs/spec/settings.md` says.
pub(crate) fn keeps_running(cx: &App) -> bool {
    let build = cx.try_global::<MenuBar>().map(|bar| bar.build);
    kept(settings::get(cx).keep_in_menu_bar, build)
}

pub(super) fn kept(chosen: Option<bool>, build: Option<protocol::Build>) -> bool {
    chosen.unwrap_or_else(|| build.is_some_and(|build| build.stamped().is_some()))
}

pub(crate) fn closing(cx: &App) -> Closing {
    if cx.try_global::<MenuBar>().is_some_and(|bar| bar.kept) { Closing::KeepsRunning } else { Closing::Quits }
}

pub(crate) fn leave(cx: &mut App) {
    let Some(bar) = cx.try_global::<MenuBar>() else { return };
    if bar.item.is_some() {
        bar.hiding.leave(cx);
    }
    cx.update_global::<MenuBar, _>(|bar, _| bar.away = true);
}

pub(crate) fn come_back(cx: &mut App) {
    if let Some(bar) = cx.try_global::<MenuBar>().filter(|bar| bar.item.is_some()) {
        bar.hiding.come_back(cx);
    }
    if cx.has_global::<MenuBar>() {
        cx.update_global::<MenuBar, _>(|bar, _| bar.away = false);
    }
    cx.activate(true);
}

pub(super) fn status(cx: &App) -> Option<&HubStatus> {
    match &cx.try_global::<MenuBar>()?.status {
        Status::Read(status) => status.as_ref(),
        Status::Reading => None,
    }
}

pub(super) fn reading(cx: &mut App) {
    set_status(Status::Reading, cx);
}

pub(super) fn read(status: Option<HubStatus>, cx: &mut App) {
    set_status(Status::Read(status), cx);
}

fn set_status(status: Status, cx: &mut App) {
    if cx.has_global::<MenuBar>() {
        cx.update_global::<MenuBar, _>(|bar, _| bar.status = status);
    }
}

pub(super) fn offered(cx: &App) -> Option<UpdateTarget> {
    cx.try_global::<MenuBar>()?.offered.clone()
}

pub(super) fn show(entries: Vec<Entry>, offered: Option<UpdateTarget>, cx: &mut App) {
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
        bar.offered = offered;
    });
}

/// Lets the app keep running in the menu bar with no item, since a test's would be in the menu bar of the machine it
/// runs on.
#[cfg(any(test, feature = "testing"))]
pub fn keep_running_without_an_item(cx: &mut App) {
    start_with(false, protocol::Build::UNSTAMPED, PathBuf::new(), cx);
}

/// Whether the window has gone to the menu bar or the tray, where nobody works in it. Never where there's neither.
/// Calls `changed` after anything about the menu bar changes, such as the app leaving for it or coming back, once the
/// update that changed it is done.
pub(crate) fn observe<V: 'static>(
    cx: &mut Context<V>,
    changed: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<MenuBar>(changed)
}

pub(crate) fn away(cx: &App) -> bool {
    cx.try_global::<MenuBar>().is_some_and(|bar| bar.away)
}

#[cfg(any(test, feature = "testing"))]
pub fn in_the_menu_bar(cx: &App) -> bool {
    away(cx)
}

#[cfg(any(test, feature = "testing"))]
pub fn shown(cx: &App) -> Vec<Entry> {
    cx.try_global::<MenuBar>().map_or_else(Vec::new, |bar| bar.shown.clone())
}

#[cfg(any(test, feature = "testing"))]
pub fn use_the_item(choice: Option<super::Choice>, cx: &mut App) {
    choosing::heard(choice.map_or(Heard::Opening, Heard::Chose), cx);
}

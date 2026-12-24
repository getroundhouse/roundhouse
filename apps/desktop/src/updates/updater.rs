use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use answer::{Answer, OwnUpdate};
use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription, Task};
use problem::{Kind, OutOfReach, Problem, Said, Shown, Step};
use source::{Heard, Kept, ToKeep};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use update_feed::Channel;
use velopack::{UpdateInfo, UpdateManager, UpdateOptions, VelopackApp};

use super::report::Found;
use super::worker::Installation;
use super::{Report, answer, location, problem, source};
use crate::{appimage, settings};

struct Updater {
    pub(super) manager: UpdateManager,
    pub(super) ready: Option<UpdateInfo>,
    pub(super) look_now: mpsc::Sender<()>,
    installation: Arc<Installation>,
    _worker: Task<()>,
}

impl Global for Updater {}

/// Velopack runs its hooks through the app's own binary, so this comes first in `main`. An update installs only as
/// the app quits or restarts for it, never as it launches.
pub fn run_hooks() -> Option<String> {
    let mut installed = None;
    let mut app = VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .on_restarted(|version| installed = Some(version.to_string()));
    // The paths `start` gives Velopack, since this is where it clears out old downloads.
    let data_dir = protocol::paths::resolve(|name| std::env::var(name).ok()).map(|paths| paths.data_dir);
    if let Some(paths) = data_dir.ok().and_then(|data_dir| location::paths(&data_dir)) {
        app = app.set_locator(paths);
    }
    app.run();
    drop(app);
    installed
}

/// Refuses a downgrade, so a feed can't take the app back to a version with a bug that's since been fixed.
pub(super) fn options() -> UpdateOptions {
    UpdateOptions { AllowVersionDowngrade: false, ..UpdateOptions::default() }
}

/// `data_dir` is where it notes how long the update server has been out of reach, and where Velopack keeps downloads
/// on Linux.
pub fn start(data_dir: &Path, runtime: Handle, cx: &mut App) {
    let installation = Installation::new(
        runtime,
        update_feed::Sources::published(),
        update_feed::KEY,
        location::paths(data_dir),
        ToKeep::until_heard(),
        OutOfReach::in_dir(data_dir),
    );
    keep_up_to_date(installation, cx);
}

pub(crate) fn channel(cx: &App) -> Channel {
    settings::get(cx).update_channel
}

pub(crate) fn switch_channel(selected: Channel, cx: &mut App) {
    if selected == channel(cx) {
        return;
    }
    settings::change(cx, |settings| settings.update_channel = selected);
    let Some(updater) = cx.try_global::<Updater>() else {
        // A build that can't update keeps any startup problem visible.
        let shown = cx.default_global::<Shown>();
        *shown = Shown { problem: shown.problem.take(), ..Shown::default() };
        return;
    };
    keep_up_to_date(Arc::clone(&updater.installation), cx);
}

pub(crate) fn ahead_of_stable(cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|shown| shown.ahead_of_stable)
}

/// The last successful check on this channel since the app opened.
pub(crate) fn checked_at(cx: &App) -> Option<SystemTime> {
    cx.try_global::<Shown>()?.checked_at
}

/// Says what it found in the sidebar, never in an alert.
pub fn check_now(cx: &mut App) {
    let Some(updater) = cx.try_global::<Updater>() else {
        if problem_shown(cx).is_none() {
            say(Answer::NotUpdating, cx);
        }
        return;
    };
    // Full only when a look is already waiting to start, which answers this too.
    let _ = updater.look_now.try_send(());
    cx.update_global::<Shown, _>(|shown, _| {
        shown.checking = true;
        shown.answer = None;
    });
}

/// A change looks again at once. Older workers, or a hub on an older release, drop the update that's ready first, so
/// a quit before the look is done installs nothing.
pub(crate) fn keep(heard: Heard, cx: &mut App) {
    let Some(updater) = cx.try_global::<Updater>() else { return };
    let kept = updater.installation.keeping.set(heard);
    look_again(kept, cx);
}

pub(crate) fn keep_without_the_hub(app: &str, cx: &mut App) {
    let Some(updater) = cx.try_global::<Updater>() else { return };
    let kept = updater.installation.keeping.failed_to_start(app);
    look_again(kept, cx);
}

fn look_again(kept: Kept, cx: &mut App) {
    let Some(updater) = cx.try_global::<Updater>() else { return };
    if kept == Kept::Same {
        return;
    }
    let _ = updater.look_now.try_send(());
    if kept == Kept::Older {
        cx.global_mut::<Updater>().ready = None;
        cx.update_global::<Shown, _>(|shown, _| shown.ready = None);
    }
}

pub(super) fn keep_up_to_date(installation: Arc<Installation>, cx: &mut App) {
    let switching = cx.has_global::<Updater>();
    if switching {
        // Drop both the old update and the task that could offer it again, even if the next check can't start.
        cx.remove_global::<Updater>();
    }
    let worker = match installation.on(channel(cx)) {
        Ok(worker) => worker,
        Err(velopack::Error::NotInstalled(_)) if !switching => return,
        Err(e) => return show(problem(Step::Check, &e), cx),
    };
    if let Some(problem) =
        location::installed(installation.paths.as_ref()).and_then(|path| location::cant_install(&path))
    {
        return show(problem, cx);
    }
    cx.set_global(Shown { checking: switching, ..Shown::default() });
    // Asking again before a look starts adds nothing, so one is enough.
    let (look_now, asked) = mpsc::channel(1);
    let manager = worker.manager.clone();
    let mut ahead = false;
    let required = installation.keeping.clone();
    let task = worker.start(&installation, asked, cx, move |report, cx| match report {
        Report::AheadOfStable => ahead = true,
        Report::Download(step) => cx.update_global::<Shown, _>(|shown, _| {
            shown.answer = None;
            shown.download = Some(step);
        }),
        Report::Finished { found, out_of_reach, checked_at, keeping } => {
            let ahead = std::mem::take(&mut ahead);
            // A newer worker or hub requirement may have invalidated this result before GPUI received it.
            if keeping == required.now() {
                record(found, out_of_reach, checked_at, ahead, cx);
            }
        }
    });
    cx.set_global(Updater { manager, ready: None, look_now, installation, _worker: task });
}

pub(crate) fn observe<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<Shown>(|_, cx| cx.notify())
}

pub(crate) fn problem_shown(cx: &App) -> Option<&Problem> {
    cx.try_global::<Shown>().and_then(|shown| shown.problem.as_ref())
}

#[cfg(test)]
pub(crate) fn checking(cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|shown| shown.checking)
}

pub(crate) fn said(cx: &App) -> Option<Said<'_>> {
    cx.try_global::<Shown>().and_then(Shown::said)
}

pub(crate) fn ready(cx: &App) -> Option<&str> {
    cx.try_global::<Shown>().and_then(|shown| shown.ready.as_deref())
}

pub(crate) fn own_update(cx: &App) -> OwnUpdate<'_> {
    let shown = cx.try_global::<Shown>();
    if let Some(next) = ready(cx) {
        OwnUpdate::Ready(next)
    } else if shown.is_some_and(|shown| shown.checking || shown.download.is_some()) {
        OwnUpdate::Checking
    } else if shown.is_some_and(|shown| shown.nothing_newer) {
        OwnUpdate::NothingNewer
    } else if cx.has_global::<Updater>() {
        OwnUpdate::NotFound
    } else {
        OwnUpdate::Never
    }
}

pub(crate) fn installs(cx: &App) -> Option<&str> {
    cx.try_global::<Updater>()?.ready.as_ref().map(|info| info.TargetFullRelease.Version.as_str())
}

#[cfg(test)]
pub(crate) fn answered(cx: &App) -> Option<Answer> {
    cx.try_global::<Shown>().and_then(|shown| shown.answer)
}

fn say(found: Answer, cx: &mut App) {
    let clear = cx.spawn(async move |cx| {
        cx.background_executor().timer(answer::SHOWN_FOR).await;
        cx.update(|cx| cx.global_mut::<Shown>().answer = None);
    });
    let shown = cx.default_global::<Shown>();
    shown.answer = Some(found);
    shown.clear_answer = Some(clear);
}

#[cfg(any(test, feature = "testing"))]
pub fn show_problem(problem: Problem, cx: &mut App) {
    show(problem, cx);
}

#[cfg(any(test, feature = "testing"))]
pub fn show_checking(cx: &mut App) {
    cx.set_global(Shown { checking: true, ..Shown::default() });
}

#[cfg(any(test, feature = "testing"))]
pub fn show_download(step: super::Download, cx: &mut App) {
    cx.set_global(Shown { download: Some(step), ..Shown::default() });
}

#[cfg(any(test, feature = "testing"))]
pub fn show_up_to_date(cx: &mut App) {
    cx.set_global(Shown { answer: Some(Answer::UpToDate), nothing_newer: true, ..Shown::default() });
}

#[cfg(any(test, feature = "testing"))]
pub fn show_ready(version: &str, cx: &mut App) {
    cx.set_global(Shown { ready: Some(version.to_string()), ..Shown::default() });
}

#[cfg(any(test, feature = "testing"))]
pub fn show_channel(selected: Channel, ahead: bool, checked_at: Option<SystemTime>, cx: &mut App) {
    settings::change(cx, |settings| settings.update_channel = selected);
    let shown = cx.default_global::<Shown>();
    shown.ahead_of_stable = ahead;
    shown.checked_at = checked_at;
    shown.nothing_newer = ahead || checked_at.is_some() || shown.nothing_newer;
}

fn record(found: Found, out_of_reach: Duration, checked_at: SystemTime, ahead: bool, cx: &mut App) {
    // What the newest look found is what installs, even when that's nothing, as when an earlier look's update would
    // no longer keep the workers at work.
    let mut ready = None;
    let outcome = found.map(|found| {
        ready = Some(found.as_ref().map(|info| info.TargetFullRelease.Version.clone()));
        cx.global_mut::<Updater>().ready = found.map(|info| *info);
    });
    let up_to_date = cx.global::<Shown>().checking && outcome.is_ok() && cx.global::<Updater>().ready.is_none();
    cx.update_global::<Shown, _>(|shown, _| {
        shown.record(outcome, out_of_reach);
        if let Some(ready) = ready {
            shown.checked_at = Some(checked_at);
            shown.ahead_of_stable = ahead;
            shown.nothing_newer = ready.is_none();
            shown.ready = ready;
        }
    });
    if up_to_date {
        say(Answer::UpToDate, cx);
    }
}

pub const HUB_ONLY: &str = "--start-hub-only";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relaunch {
    Desktop,
    HubOnly,
    None,
}

/// Stop offering this download after scheduling it or deferring it to the next check.
pub(crate) fn clear_ready(cx: &mut App) {
    cx.global_mut::<Updater>().ready = None;
    cx.update_global::<Shown, _>(|shown, _| shown.ready = None);
}

/// Schedule installation only after the old hub has let go of its lock.
pub(crate) fn install(relaunch: Relaunch, cx: &mut App) -> bool {
    let failure = match apply(relaunch, cx) {
        Some(Ok(())) => {
            clear_ready(cx);
            return true;
        }
        Some(Err(e)) => problem(Step::Install, &e),
        None => Problem { kind: Kind::Failed(Step::Install), detail: "nothing is downloaded".to_string() },
    };
    tracing::error!(name: "update.uninstalled", error = %failure.detail, "Couldn't install the update");
    cx.default_global::<Shown>().problem = Some(failure);
    false
}

/// On Linux the updater runs from inside the `AppImage`'s mount, and goes on after the app quits, so it holds the
/// mount up.
pub(super) fn apply(relaunch: Relaunch, cx: &App) -> Option<Result<(), velopack::Error>> {
    let Some(Updater { manager, ready: Some(info), .. }) = cx.try_global::<Updater>() else { return None };
    let args = if relaunch == Relaunch::HubOnly { vec![HUB_ONLY.to_owned()] } else { vec![] };
    Some(appimage::sharing_mount(|| manager.wait_exit_then_apply_updates(info, true, relaunch != Relaunch::None, args)))
}

/// Shows a problem that no later look clears, since there won't be one.
fn show(problem: Problem, cx: &mut App) {
    cx.set_global(Shown { problem: Some(problem), ..Shown::default() });
}

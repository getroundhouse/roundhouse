use std::path::Path;
use std::time::{Duration, SystemTime};

use answer::{Answer, OwnUpdate};
use flume::RecvTimeoutError;
use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription};
use problem::{Kind, OutOfReach, Problem, Said, Shown, Step};
use source::{Heard, Kept, SignedSource, ToKeep};
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, UpdateOptions, VelopackApp};

use super::report::Found;
use super::{Report, answer, location, problem, source};
use crate::appimage;

/// Often enough that a release shows within minutes of being published.
const CHECK_EVERY: Duration = Duration::from_mins(10);

type Reports = (flume::Sender<Report>, flume::Receiver<Report>);

struct Updater {
    pub(super) manager: UpdateManager,
    pub(super) ready: Option<UpdateInfo>,
    pub(super) look_now: flume::Sender<()>,
    pub(super) keeping: ToKeep,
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
pub fn start(data_dir: &Path, cx: &mut App) {
    let paths = location::paths(data_dir);
    let keeping = ToKeep::until_heard();
    let reports = flume::unbounded();
    let source =
        SignedSource::new(update_feed::Sources::published(), update_feed::KEY, keeping.clone(), reports.0.clone());
    let manager = match UpdateManager::new(source, Some(options()), paths.clone()) {
        Ok(manager) => manager,
        Err(velopack::Error::NotInstalled(_)) => return,
        Err(e) => return show(problem(Step::Check, &e), cx),
    };
    if let Some(problem) = location::installed(paths.as_ref()).and_then(|installed| location::cant_install(&installed))
    {
        return show(problem, cx);
    }
    keep_up_to_date(manager, keeping, OutOfReach::in_dir(data_dir), reports, cx);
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
    let kept = updater.keeping.set(heard);
    look_again(kept, cx);
}

pub(crate) fn keep_without_the_hub(app: &str, cx: &mut App) {
    let Some(updater) = cx.try_global::<Updater>() else { return };
    let kept = updater.keeping.failed_to_start(app);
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

pub(super) fn keep_up_to_date(
    manager: UpdateManager,
    keeping: ToKeep,
    out_of_reach: OutOfReach,
    (reports, reported): Reports,
    cx: &mut App,
) {
    // Asking again before a look starts adds nothing, so one is enough.
    let (look_now, asked) = flume::bounded(1);
    cx.set_global(Shown::default());
    cx.set_global(Updater { manager: manager.clone(), ready: None, look_now, keeping: keeping.clone() });
    // A separate thread, since a look blocks, a download can take minutes, and GPUI's background threads are the
    // ones the app's calls to its hub go through.
    std::thread::spawn(move || keep_looking(&manager, &keeping, &asked, &reports, &out_of_reach));
    cx.spawn(async move |cx| {
        while let Ok(report) = reported.recv_async().await {
            cx.update(|cx| match report {
                Report::Download(step) => cx.update_global::<Shown, _>(|shown, _| {
                    shown.answer = None;
                    shown.download = Some(step);
                }),
                Report::Finished { found, out_of_reach } => record(found, out_of_reach, cx),
            });
        }
    })
    .detach();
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
    let shown = cx.default_global::<Shown>();
    shown.answer = Some(found);
    shown.answers += 1;
    let this = shown.answers;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(answer::SHOWN_FOR).await;
        cx.update(|cx| {
            if cx.global::<Shown>().answers == this {
                cx.global_mut::<Shown>().answer = None;
            }
        });
    })
    .detach();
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

/// A look during which what to keep changed is followed by another at once, since what it found may not keep it.
pub(super) fn keep_looking(
    manager: &UpdateManager,
    to_keep: &ToKeep,
    asked: &flume::Receiver<()>,
    reports: &flume::Sender<Report>,
    out_of_reach: &OutOfReach,
) {
    loop {
        let keeping = to_keep.now();
        let found = newest(manager);
        let reached = !matches!(&found, Err(problem) if problem.kind == Kind::Unreachable);
        // Whoever has asked by now hears what this look found, so whoever asks from here on waits for the next look.
        let _ = asked.drain();
        let elapsed = out_of_reach.note(reached, SystemTime::now());
        if reports.send(Report::Finished { found, out_of_reach: elapsed }).is_err() {
            return;
        }
        if to_keep.now() != keeping {
            continue;
        }
        if matches!(asked.recv_timeout(CHECK_EVERY), Err(RecvTimeoutError::Disconnected)) {
            return;
        }
    }
}

pub(super) fn newest(manager: &UpdateManager) -> Found {
    match manager.check_for_updates().map_err(|e| problem(Step::Check, &e))? {
        UpdateCheck::UpdateAvailable(info) => {
            manager.download_updates(&info, None).map_err(|e| problem(Step::Download, &e))?;
            Ok(Some(info))
        }
        UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => Ok(None),
    }
}

fn record(found: Found, out_of_reach: Duration, cx: &mut App) {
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

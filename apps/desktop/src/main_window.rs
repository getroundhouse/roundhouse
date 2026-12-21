use gpui_kit::{AnyWindowHandle, App, AppContext as _, Global};

use crate::timers::Timers;

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

pub(crate) fn keep(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(MainWindow(window));
}

pub(crate) fn handle(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<MainWindow>().map(|main| main.0)
}

/// Once what the app keeps on this device is saved and app-owned tasks finish, waiting up to [`Timers::keeping`],
/// since nothing else holds quitting back once the window has gone. A test, which can't quit, has `quit` say so.
pub fn quit_once_it_closes(quit: fn(&mut App), cx: &mut App) {
    cx.on_window_closed(move |cx, closed| {
        if handle(cx).is_some_and(|main| main.window_id() == closed) {
            let by = crate::runtime::begin_shutdown_deadline(Timers::of(cx).keeping, cx);
            crate::app::snapshot_rrpc_cutoff(by, cx);
            let mut pending = crate::app::on_their_way(cx);
            pending.extend(crate::saving::all_saved(cx));
            let tasks = crate::runtime::tasks(cx);
            cx.spawn(async move |cx| {
                if let Some(tasks) = tasks {
                    crate::runtime::wait_all_on(tasks.handle(), pending, Some(&tasks), by).await;
                } else if by > std::time::Instant::now() {
                    cx.background_spawn(async move { crate::saving::wait_until_saved(pending, by) }).await;
                }
                cx.update(quit);
            })
            .detach();
        }
    })
    .detach();
}

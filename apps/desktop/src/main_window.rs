use std::time::Instant;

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

/// Once what the app keeps on this device is saved, waiting up to [`Timers::keeping`], since nothing else holds
/// quitting back once the window has gone. A test, which can't quit, has `quit` say so.
pub fn quit_once_it_closes(quit: fn(&mut App), cx: &mut App) {
    cx.on_window_closed(move |cx, closed| {
        if handle(cx).is_some_and(|main| main.window_id() == closed) {
            let (saved, by) = (crate::saving::all_saved(cx), Instant::now() + Timers::of(cx).keeping);
            cx.spawn(async move |cx| {
                // On one of the executor's threads, as quitting's other waits are.
                cx.background_spawn(async move { crate::saving::wait_until_saved(saved, by) }).await;
                cx.update(quit);
            })
            .detach();
        }
    })
    .detach();
}

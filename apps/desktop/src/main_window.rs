use gpui_kit::{AnyWindowHandle, App, Global};

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

pub(crate) fn keep(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(MainWindow(window));
}

pub(crate) fn handle(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<MainWindow>().map(|main| main.0)
}

/// Once what the app keeps on this device is saved and app-owned tasks finish, waiting up to
/// [`crate::timers::Timers::keeping`], since nothing else holds quitting back once the window has gone. A test, which
/// can't quit, has `quit` say so.
pub fn quit_once_it_closes(quit: fn(&mut App), cx: &mut App) {
    cx.on_window_closed(move |cx, closed| {
        if handle(cx).is_some_and(|main| main.window_id() == closed) {
            let wait = crate::app::wait_for_saves(Vec::new(), cx);
            cx.spawn(async move |cx| {
                wait.await;
                cx.update(quit);
            })
            .detach();
        }
    })
    .detach();
}

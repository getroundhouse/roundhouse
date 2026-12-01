use gpui_kit::{AnyWindowHandle, App, Global};

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

pub(crate) fn keep(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(MainWindow(window));
}

pub(crate) fn handle(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<MainWindow>().map(|main| main.0)
}

/// A test, which can't quit, has `quit` say so.
pub fn quit_once_it_closes(quit: fn(&mut App), cx: &mut App) {
    cx.on_window_closed(move |cx, closed| {
        if handle(cx).is_some_and(|main| main.window_id() == closed) {
            quit(cx);
        }
    })
    .detach();
}

//! The app's own window, apart from any other it opens, such as the strip that floats over another app while it's
//! dictated into. Closing it quits the app, unless the app keeps running in the menu bar, which sends it there rather
//! than letting it close. What's asked or told where nothing gives a window goes over it.

use gpui_kit::{AnyWindowHandle, App, Global};

/// The window [`crate::open_main_window`] opened last.
struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

/// Has `window` be the app's own.
pub(crate) fn keep(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(MainWindow(window));
}

/// The app's own window, once it has opened one.
pub(crate) fn handle(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<MainWindow>().map(|main| main.0)
}

/// Has the app `quit` once its own window closes, and not when another does. As the app runs, `quit` quits it, and a
/// test, which can't quit, has it say so.
pub fn quit_once_it_closes(quit: fn(&mut App), cx: &mut App) {
    cx.on_window_closed(move |cx, closed| {
        if handle(cx).is_some_and(|main| main.window_id() == closed) {
            quit(cx);
        }
    })
    .detach();
}

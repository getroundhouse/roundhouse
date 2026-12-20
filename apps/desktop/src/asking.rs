use gpui_kit::{App, SharedString, Window};

use crate::main_window;

pub(crate) struct Question {
    /// The answers are found by `{id}-keep` and `{id}-act`.
    pub(crate) id: &'static str,
    pub(crate) title: SharedString,
    pub(crate) says: SharedString,
    /// Such as Cancel or Keep working, which Enter and Escape give too.
    pub(crate) keep: &'static str,
    pub(crate) act: &'static str,
    /// Acting can't be undone from where it's asked, so its answer is filled in the error's colour.
    pub(crate) removes: bool,
}

pub(crate) fn ask(asked: Question, window: &mut Window, cx: &mut App, act: impl Fn(&mut Window, &mut App) + 'static) {
    ask_and_hear(asked, window, cx, act, |_, _| {});
}

/// `closed` runs however it's answered.
pub(crate) fn ask_and_hear(
    asked: Question,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
    closed: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (act, closed) = (std::rc::Rc::new(act), std::rc::Rc::new(closed));
    look::open_dialog(window, cx, move |_, _| {
        let (act, closed) = (act.clone(), closed.clone());
        let kind = if asked.removes { look::ButtonKind::Removes } else { look::ButtonKind::Main };
        let id = asked.id;
        look::dialog(asked.title.clone())
            .lead(asked.says.clone())
            .closes(look::button(format!("{id}-keep"), look::ButtonKind::Edged, look::ControlSize::Large, asked.keep))
            .confirms(look::button(format!("{id}-act"), kind, look::ControlSize::Large, asked.act))
            .careful()
            .on_confirm(move |window, cx| {
                act(window, cx);
                true
            })
            .on_close(move |window, cx| closed(window, cx))
    });
}

/// Asks over the app's window, for what has no window to ask over.
pub(crate) fn ask_over_the_app(asked: Question, cx: &mut App, act: impl Fn(&mut Window, &mut App) + 'static) {
    let Some(window) = main_window::handle(cx) else { return };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| ask(asked, window, cx, act));
    });
}

pub(crate) fn tell(title: impl Into<SharedString>, says: impl Into<SharedString>, cx: &mut App) {
    let (title, says) = (title.into(), says.into());
    let Some(window) = main_window::handle(cx) else { return };
    // Once the window is free: a menu's action arrives while its window is dispatching it, and a window can't be
    // updated from inside its own update.
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            look::open_dialog(window, cx, move |_, _| {
                look::dialog(title.clone()).lead(says.clone()).confirms(look::button(
                    "told-ok",
                    look::ButtonKind::Main,
                    look::ControlSize::Large,
                    "OK",
                ))
            });
        });
    });
}

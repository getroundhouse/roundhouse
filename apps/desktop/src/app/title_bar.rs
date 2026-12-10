//! The window has no title bar, so the strip along its top stands in for one: dragging it moves the window, and
//! double-clicking it does what double-clicking a title bar does.

use gpui_kit::{
    App, Context, Div, InteractiveElement as _, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _,
    Stateful, Styled as _, Window, WindowControlArea, div,
};

use super::AppView;
use crate::machine::Machine;
use crate::sides::WindowButtons;

/// A regular bar's, since the bars along the top of the window's panes fill it.
pub(crate) const TOP_STRIP: look::BarSize = look::BarSize::Regular;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleBar {
    /// It asks the system what a double click does. On a Mac and Linux.
    App,
    /// Windows' own hit test takes the strip for a title bar, since GPUI's Windows backend can't start a move or
    /// answer a double click for the app.
    Windows,
}

impl TitleBar {
    pub(crate) const OF_THE_SYSTEM: Self = if cfg!(target_os = "windows") { Self::Windows } else { Self::App };
}

pub(super) fn buttons_in_this_frame(window: &Window, cx: &App) -> WindowButtons {
    match Machine::of(cx).title_bar {
        _ if window.is_fullscreen() => WindowButtons::Absent,
        TitleBar::Windows => WindowButtons::AtTheEnd,
        TitleBar::App if cfg!(target_os = "macos") => WindowButtons::InTheCorner,
        TitleBar::App => WindowButtons::Absent,
    }
}

/// Whatever the system has, so a test can stand in for Windows, where the tests mostly don't build.
#[cfg(any(test, feature = "testing"))]
pub fn the_title_bar_is(title_bar: TitleBar, cx: &mut App) {
    crate::machine::given(cx).title_bar = title_bar;
}

/// Goes in before what the window shows, so it's under all of it, and what hides what's under it from the pointer
/// hides the strip too.
pub(super) fn stands_in(root: Stateful<Div>, window: &Window, cx: &mut Context<AppView>) -> Stateful<Div> {
    let title_bar = Machine::of(cx).title_bar;
    let strip = div().absolute().top_0().left_0().w_full().h(TOP_STRIP.height(window)).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |t, event: &MouseDownEvent, window, cx| t.pressed_the_strip(title_bar, event, window, cx)),
    );
    match title_bar {
        // GPUI answers Windows' hit test as a title bar over what's marked so, and nowhere that hides it. A press
        // there is then one on the window's frame, which GPUI doesn't capture the mouse for, and while the pointer is
        // over the strip it says no button is held on each move. So what follows a held pointer in the strip, as a
        // text field does as it selects, hides the strip, as Home's search does.
        TitleBar::Windows => root.child(strip.window_control_area(WindowControlArea::Drag)),
        // Moves anywhere in the window, since the first can already be off the strip.
        TitleBar::App => root
            .child(strip)
            .on_mouse_move(cx.listener(|t, event: &MouseMoveEvent, window, _| {
                if std::mem::take(&mut t.moving_window) && event.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, _| t.moving_window = false)),
    }
}

impl AppView {
    /// It hears a press after everything over it. One of the kit's buttons, or anything that takes focus, marks a press
    /// as taken, and a greyed-out button stops it, so it never gets here.
    fn pressed_the_strip(&mut self, title_bar: TitleBar, event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
        if window.default_prevented() {
            // GPUI hands Windows a press on the strip once the app is done with it, unless it's stopped, and Windows
            // would take it for its title bar's and move the window.
            if title_bar == TitleBar::Windows {
                cx.stop_propagation();
            }
            return;
        }
        // Pressing a title bar leaves focus where it was.
        window.prevent_default();
        match title_bar {
            // Windows moves the window, once the press goes on to it.
            TitleBar::Windows => {}
            TitleBar::App => {
                self.moving_window = event.click_count != 2;
                if event.click_count == 2 {
                    window.titlebar_double_click();
                }
            }
        }
    }
}

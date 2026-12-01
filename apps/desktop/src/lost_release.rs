//! On Windows, a press on the window's frame or what Windows takes for its title bar reaches the app first, and unless
//! the app stops it, Windows then runs a loop of its own that takes the release. GPUI makes none up once the loop ends,
//! so the window is given one here. GPUI on Windows says no button is held on every move over the frame or a title bar,
//! even while one is, so this asks the system.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Styled as _,
    Window, canvas,
};

use crate::machine::Machine;

/// The window's view keeps it, so it holds from one frame to the next.
#[derive(Clone, Default)]
pub(crate) struct Unreleased(Rc<Cell<bool>>);

impl Unreleased {
    /// The window's view draws it before the rest of what it draws, so it hears each one first.
    pub(crate) fn hears(&self) -> impl IntoElement {
        let unreleased = self.clone();
        canvas(|_, _, _| {}, move |_, (), window, _| unreleased.listen(window)).absolute()
    }

    fn listen(&self, window: &mut Window) {
        let pressed = self.0.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                pressed.set(true);
            }
        });
        let released = self.0.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                released.set(false);
            }
        });
        let unreleased = self.0.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture
                || !unreleased.get()
                || event.pressed_button == Some(MouseButton::Left)
                || (Machine::of(cx).left_button)() == Button::Down
            {
                return;
            }
            unreleased.set(false);
            // The release goes first, so nothing follows the pointer as if the button were still down. Neither can be
            // dispatched from in here, since GPUI holds the window's listeners while it dispatches.
            cx.stop_propagation();
            let moved = event.clone();
            window.defer(cx, move |window, cx| {
                let (position, modifiers) = (moved.position, moved.modifiers);
                let up = MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 };
                window.dispatch_event(PlatformInput::MouseUp(up), cx);
                window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            });
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Down,
    Up,
}

/// Only Windows is asked, and a test can't run there, or hold its button.
#[cfg(any(test, feature = "testing"))]
pub fn the_left_button_is(button: Button, cx: &mut gpui_kit::App) {
    crate::machine::given(cx).left_button = match button {
        Button::Down => || Button::Down,
        Button::Up => || Button::Up,
    };
}

pub(crate) use system::left_button;

#[cfg(target_os = "windows")]
mod system {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};

    use super::Button;

    /// Whether the left button is down now, since a release that went to another window, or to Windows' own loop, is
    /// never read here.
    /// `GetAsyncKeyState` reads the buttons as they're built, so with them swapped, Windows' left is the right one.
    pub(crate) fn left_button() -> Button {
        // SAFETY: it takes no pointer, and any index.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let built = if swapped { VK_RBUTTON } else { VK_LBUTTON };
        // SAFETY: it takes no pointer, and any key.
        let state = unsafe { GetAsyncKeyState(i32::from(built)) };
        // The high bit says it's down.
        if state < 0 { Button::Down } else { Button::Up }
    }
}

#[cfg(not(target_os = "windows"))]
mod system {
    use super::Button;

    /// It's only asked when a move has said the button isn't held, which elsewhere is so.
    pub(crate) fn left_button() -> Button {
        Button::Up
    }
}

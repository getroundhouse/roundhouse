//! The window leaving for the system tray and coming back, which Windows does by hiding it and showing it again,
//! since GPUI's app hides nothing there. A hidden window has no button on the taskbar and no place in Alt-Tab, as an
//! app that lives in the tray has it. Windows tells the window of each change at once, through GPUI's own window
//! procedure, which drops what it's told while the app is busy, as it is whenever this is called, so each change
//! waits until the app is done, as GPUI's own `activate_window` does there.

use gpui_kit::App;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
};

/// The app's own window, as Windows knows it, or `None` where it had none as the app started, as in a test.
pub(in super::super::super) struct Hiding(Option<HWND>);

impl Hiding {
    /// Reads the app's own window as the app starts, since later the window may be lent out, as it is while it
    /// closes, which is when it leaves.
    pub(in super::super::super) fn of(cx: &mut App) -> Self {
        let main = crate::main_window::handle(cx);
        let window = main.and_then(|main| main.update(cx, |_, window, _| crate::window_handle::hwnd(window)).ok());
        Self(window.flatten())
    }

    /// Hides the window, which takes it off the taskbar.
    pub(in super::super::super) fn leave(&self, cx: &App) {
        let Some(window) = self.0 else { return };
        once_done(cx, move || {
            // SAFETY: it takes the app's own window, open until the app quits, and a constant. One that has gone fails.
            unsafe { ShowWindow(window, SW_HIDE) };
        });
    }

    /// Shows the window as it was left, maximized or not, or restores it if it was minimized, and brings it in front,
    /// which the app is let do while it answers a click on its icon.
    pub(in super::super::super) fn come_back(&self, cx: &App) {
        let Some(window) = self.0 else { return };
        once_done(cx, move || {
            // SAFETY: each takes the app's own window, open until the app quits, and a constant. One that has gone
            // fails.
            unsafe {
                let shows = if IsIconic(window) == 0 { SW_SHOW } else { SW_RESTORE };
                ShowWindow(window, shows);
                SetForegroundWindow(window);
            }
        });
    }
}

/// Runs `change` on the main thread once the app is done with what it's doing.
fn once_done(cx: &App, change: impl FnOnce() + 'static) {
    cx.foreground_executor().spawn(async move { change() }).detach();
}

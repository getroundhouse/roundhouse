//! The strip's window, which a click goes through, to whatever is under it, and which stays while the app is hidden.

use gpui_kit::Window;
use objc2_app_kit::NSView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Has `window` let every click through to what's under it, and stay when the app is hidden. GPUI's panel can still
/// become the key window, so a click on it would take focus from the app being typed in. And hiding an app hides each
/// of its windows that can be hidden, as hiding Roundhouse while it runs in the menu bar would hide the strip over
/// the app in front. Where the system gives no view for the window, it's left as it is.
pub(crate) fn float_apart(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    // SAFETY: AppKit's handle is the window's view, which lives as long as the window, which `window` borrows.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    if let Some(window) = view.window() {
        window.setIgnoresMouseEvents(true);
        window.setCanHide(false);
    }
}

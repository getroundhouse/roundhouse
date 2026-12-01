use gpui_kit::{App, Window, WindowInsets};

/// A phone's safe area for a test's window, which has none. Only GPUI's own tests can give its test window one.
#[cfg(feature = "testing")]
struct Given(gpui_kit::Edges<gpui_kit::Pixels>);

#[cfg(feature = "testing")]
impl gpui_kit::Global for Given {}

#[cfg(feature = "testing")]
pub fn the_safe_area_is(safe_area: gpui_kit::Edges<gpui_kit::Pixels>, cx: &mut App) {
    cx.set_global(Given(safe_area));
}

#[cfg(feature = "testing")]
pub(crate) fn insets(window: &Window, cx: &App) -> WindowInsets {
    let insets = window.insets();
    match cx.try_global::<Given>() {
        Some(Given(safe_area)) => WindowInsets { safe_area: *safe_area, ..insets },
        None => insets,
    }
}

#[cfg(not(feature = "testing"))]
pub(crate) fn insets(window: &Window, _: &App) -> WindowInsets {
    window.insets()
}

//! The app hides the system's title bar, and GPUI's Windows backend hides its buttons with it, so the app draws them.

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    AccessibleAction, App, Font, Global, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowControlArea, deferred, div, font,
    px,
};
use look::IconSizing as _;

use super::TOP_STRIP;
use crate::sides::{self, WindowButtons};

/// Segoe MDL2 Assets has the same glyphs at the same code points, on Windows 10.
const ICON_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
const GLYPH_SIZE: Pixels = px(10.0);
/// The buttons' drawing priority: over a dialog, which the kit draws from 10 up over a backdrop that's a title bar to
/// Windows, so the buttons still work while one is open, and under the menus and tooltips it draws at 100 and 200.
const PRIORITY: usize = 50;

#[derive(Clone, Copy)]
enum Button {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Button {
    fn id(self) -> &'static str {
        match self {
            Button::Minimize => "window-minimize",
            Button::Maximize | Button::Restore => "window-maximize",
            Button::Close => "window-close",
        }
    }

    fn area(self) -> WindowControlArea {
        match self {
            Button::Minimize => WindowControlArea::Min,
            Button::Maximize | Button::Restore => WindowControlArea::Max,
            Button::Close => WindowControlArea::Close,
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Button::Minimize => "\u{E921}",
            Button::Maximize => "\u{E922}",
            Button::Restore => "\u{E923}",
            Button::Close => "\u{E8BB}",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Button::Minimize => IconName::WindowMinimize,
            Button::Maximize => IconName::WindowMaximize,
            Button::Restore => IconName::WindowRestore,
            Button::Close => IconName::WindowClose,
        }
    }

    fn says(self) -> &'static str {
        match self {
            Button::Minimize => "Minimize",
            Button::Maximize => "Maximize",
            Button::Restore => "Restore",
            Button::Close => "Close",
        }
    }
}

/// GPUI answers Windows' hit test over each with the button it's marked as, and its Windows backend minimizes,
/// maximizes, restores or closes the window as a press there is let go. Each hides the strip from the pointer, so the
/// press is the button's and nothing in the app hears it.
pub(super) fn of_windows(window: &Window, cx: &mut App) -> Option<impl IntoElement> {
    if sides::placed_buttons(cx) != WindowButtons::AtTheEnd {
        return None;
    }
    let glyphs = Glyphs::of(cx);
    let colors = look::colors(cx);
    // Dimmed while another window is active, as Windows dims its windows' buttons.
    let colour = if window.is_window_active() { colors.text } else { colors.text_muted };
    let (faint, red) = shades(colors, colour);
    let drawn = |button: Button, shade: Shade| drawn(button, glyphs.as_ref(), colour, shade, window);
    let maximize = if window.is_maximized() { Button::Restore } else { Button::Maximize };
    // A third of the room `sides` leaves them each.
    let buttons = h_flex()
        .w(sides::WINDOWS_BUTTONS_WIDTH)
        .h(TOP_STRIP.height(window))
        .child(drawn(Button::Minimize, faint))
        .child(drawn(maximize, faint))
        .child(drawn(Button::Close, red));
    Some(div().absolute().top_0().right_0().child(deferred(buttons).with_priority(PRIORITY)))
}

#[expect(clippy::disallowed_methods, reason = "Windows' own shades for its caption buttons, not strengths")]
fn shades(colors: &look::Colors, colour: Hsla) -> (Shade, Shade) {
    let faint = Shade { hover: colors.text.opacity(0.06), pressed: colors.text.opacity(0.04), text: colour };
    let red = colors.windows_close;
    (faint, Shade { hover: red, pressed: red.opacity(0.9), text: colors.on_windows_close })
}

#[derive(Clone, Copy)]
struct Shade {
    hover: Hsla,
    pressed: Hsla,
    text: Hsla,
}

/// A screen reader presses it by its accessible action, since it has no click handler.
fn drawn(button: Button, glyphs: Option<&Font>, colour: Hsla, shade: Shade, window: &Window) -> impl IntoElement {
    let drawn = div()
        .id(button.id())
        .role(Role::Button)
        .aria_label(button.says())
        .on_a11y_action(AccessibleAction::Click, move |_, window, _| system::press(button, window))
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .window_control_area(button.area())
        .text_color(colour)
        .hover(move |style| style.bg(shade.hover).text_color(shade.text))
        .active(move |style| style.bg(shade.pressed).text_color(shade.text));
    let drawn = match glyphs {
        Some(glyphs) => drawn.font(glyphs.clone()).text_size(GLYPH_SIZE).child(button.glyph()),
        None => drawn.child(Icon::new(button.icon()).sized(look::IconSize::Regular, window)),
    };
    drawn.test_support()
}

/// GPUI doesn't try a font's fallbacks when the font itself is missing, so the one that's there is chosen here.
struct Glyphs(Option<Font>);

impl Global for Glyphs {}

impl Glyphs {
    fn of(cx: &mut App) -> Option<Font> {
        if let Some(Glyphs(found)) = cx.try_global::<Glyphs>() {
            return found.clone();
        }
        let installed = cx.text_system().all_font_names();
        let found = ICON_FONTS.into_iter().find(|family| installed.iter().any(|name| name == family)).map(font);
        cx.set_global(Glyphs(found.clone()));
        found
    }
}

#[cfg(target_os = "windows")]
mod system {
    use gpui_kit::Window;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_SYSCOMMAND,
    };

    use super::Button;

    /// Close asks the window to close, as the button does, so quitting asks first about what it would lose.
    pub(super) fn press(button: Button, window: &Window) {
        let command = match button {
            Button::Minimize => SC_MINIMIZE,
            Button::Maximize => SC_MAXIMIZE,
            Button::Restore => SC_RESTORE,
            Button::Close => SC_CLOSE,
        };
        let Some(hwnd) = crate::window_handle::hwnd(window) else { return };
        // SAFETY: it takes this window's handle, which is open while the window is drawn, and a message that carries
        // no pointer.
        unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0) };
    }
}

#[cfg(not(target_os = "windows"))]
mod system {
    /// Only Windows draws the buttons, and a test that stands in for it elsewhere can't ask for an accessible action.
    pub(super) fn press(_: super::Button, _: &gpui_kit::Window) {}
}

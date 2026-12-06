//! The app hides the system's title bar, and GPUI's Windows backend hides its buttons with it, so the app draws them.

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    AccessibleAction, App, Font, Global, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowControlArea, deferred, div, font,
    px,
};

use super::TOP_STRIP;
use crate::sides::{self, WindowButtons};
use look::{IconSizing as _, InRegion as _};

/// Segoe MDL2 Assets has the same glyphs at the same code points, on Windows 10.
const ICON_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
const GLYPH_SIZE: Pixels = px(10.);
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
    /// The middle one, which restores a maximized window and maximizes any other.
    fn maximize_or_restore(maximized: bool) -> Self {
        if maximized { Button::Restore } else { Button::Maximize }
    }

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
    let colour = glyph_colour(colors, window.is_window_active());
    let (faint, red) = shades(colors, colour);
    let drawn = |button: Button, shade: Shade| drawn(button, glyphs.as_ref(), colour, shade);
    let maximize = Button::maximize_or_restore(window.is_maximized());
    // A third of the room `sides` leaves them each.
    let buttons = h_flex()
        .region(look::Region::WindowButtons)
        .w(sides::WINDOWS_BUTTONS_WIDTH)
        .h(TOP_STRIP.height())
        .child(drawn(Button::Minimize, faint))
        .child(drawn(maximize, faint))
        .child(drawn(Button::Close, red));
    Some(div().absolute().top_0().right_0().child(deferred(buttons).with_priority(PRIORITY)))
}

/// Dimmed while another window is active, as Windows dims its windows' buttons.
fn glyph_colour(colors: &look::Colors, active: bool) -> Hsla {
    if active { colors.text } else { colors.text_muted }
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
fn drawn(button: Button, glyphs: Option<&Font>, colour: Hsla, shade: Shade) -> impl IntoElement {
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
        None => drawn.child(Icon::new(button.icon()).sized(look::IconSize::Regular)),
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
        let found = icon_font(&cx.text_system().all_font_names()).map(font);
        cx.set_global(Glyphs(found.clone()));
        found
    }
}

/// The first of Windows' icon fonts that's installed, or `None` for the kit's icons.
fn icon_font(installed: &[String]) -> Option<&'static str> {
    ICON_FONTS.into_iter().find(|family| installed.iter().any(|name| name == family))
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

#[cfg(test)]
mod tests {
    use super::{Button, glyph_colour, icon_font, shades};
    use gpui_kit::WindowControlArea;

    #[spec_link::spec(
        "window/windows-buttons.md",
        "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip"
    )]
    #[test]
    fn the_middle_button_restores_a_maximized_window_and_maximizes_any_other() {
        assert_eq!(Button::maximize_or_restore(true).says(), "Restore");
        assert_eq!(Button::maximize_or_restore(false).says(), "Maximize");
    }

    #[spec_link::spec(
        "window/windows-buttons.md",
        "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip"
    )]
    #[test]
    fn the_glyphs_are_windows_icon_font_or_else_windows_10s_or_else_the_kits_icons() {
        let installed = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();

        let on_windows_11 = installed(&["Segoe UI", "Segoe MDL2 Assets", "Segoe Fluent Icons"]);
        assert_eq!(icon_font(&on_windows_11), Some("Segoe Fluent Icons"));
        assert_eq!(icon_font(&installed(&["Segoe UI", "Segoe MDL2 Assets"])), Some("Segoe MDL2 Assets"), "Windows 10");
        assert_eq!(icon_font(&installed(&["Segoe UI"])), None, "the kit's icons");
    }

    #[spec_link::spec(
        "window/windows-buttons.md",
        "the-window-has-windows-three-buttons-at-the-right-end-of-the-strip"
    )]
    #[test]
    fn each_button_is_marked_as_the_windows_control_it_is() {
        let areas = [Button::Minimize, Button::Maximize, Button::Restore, Button::Close].map(Button::area);

        let windows =
            [WindowControlArea::Min, WindowControlArea::Max, WindowControlArea::Max, WindowControlArea::Close];
        assert_eq!(areas, windows);
    }

    #[spec_link::spec("window/windows-buttons.md", "the-window-s-buttons-look-as-windows-draws-its-windows-buttons")]
    #[test]
    fn the_symbols_are_in_the_texts_colour_dimmed_while_another_window_is_active() {
        let colors = look::Colors::dark();

        assert_eq!(glyph_colour(&colors, true), colors.text);
        assert_eq!(glyph_colour(&colors, false), colors.text_muted);
    }

    #[spec_link::spec("window/windows-buttons.md", "the-window-s-buttons-look-as-windows-draws-its-windows-buttons")]
    #[test]
    #[expect(clippy::disallowed_methods, reason = "Windows' own shades for its caption buttons, not strengths")]
    fn under_the_pointer_a_button_has_a_faint_shade_and_close_turns_windows_red_with_a_white_symbol() {
        let colors = look::Colors::dark();

        let (faint, red) = shades(&colors, colors.text_muted);

        assert_eq!(faint.hover, colors.text.opacity(0.06), "a faint shade of the text's colour");
        assert_eq!(faint.text, colors.text_muted, "the symbol keeps its colour");
        assert_eq!((red.hover, red.text), (colors.windows_close, colors.on_windows_close));
    }
}

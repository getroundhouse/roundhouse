use gpui_kit::{App, Pixels, Window, px};

use super::Sides;

/// How far macOS's buttons are asked to sit from the window's top and its left.
pub(crate) const WINDOW_BUTTONS_INSET: Pixels = px(12.0);
/// On macOS 27 each is 14px wide and they're 9px apart.
const MACOS_BUTTONS_WIDTH: Pixels = px(60.0);
/// Leaves the next button's icon about as far from macOS's buttons as they are from each other.
const AFTER_MACOS_BUTTONS: Pixels = px(6.0);
const CORNER_BUTTON: look::ControlSize = look::ControlSize::Small;
const BETWEEN_THE_BUTTONS: look::Space = look::Space::XSmall;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MenusButton {
    /// There's none on a Mac, whose menu bar has the menus.
    #[default]
    Absent,
    InTheCorner,
}
/// Each 46px, as Windows draws them.
pub(crate) const WINDOWS_BUTTONS_WIDTH: Pixels = px(46.0 * 3.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WindowButtons {
    /// macOS's buttons, in the top left corner.
    InTheCorner,
    /// Windows' three, which the app draws.
    AtTheEnd,
    /// There are none in full screen, where the system puts them away, or on Linux.
    #[default]
    Absent,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum AtTheTop {
    /// The workspace's header, or Home's bar.
    Header,
    RightSidebar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Insets {
    pub(crate) start: Pixels,
    pub(crate) end: Pixels,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Clearance {
    buttons: WindowButtons,
    menus: MenusButton,
    /// Left then right, from the window's edge.
    shown: (Pixels, Pixels),
    /// The hub switcher is beside the toggle while the sidebar is closed.
    compact_hub: bool,
}

impl Clearance {
    pub(super) fn new(buttons: WindowButtons, menus: MenusButton, shown: (Pixels, Pixels), compact_hub: bool) -> Self {
        Self { buttons, menus, shown, compact_hub }
    }

    /// What's beside a sidebar clears only what the sidebar doesn't cover, which at the left is nothing while it's
    /// open. The right sidebar's top clears the buttons whenever it shows, even partway through its slide.
    ///
    /// `button` is how wide a button in the corner is, in the window this is for.
    pub(super) fn of(self, at: AtTheTop, button: Pixels) -> Insets {
        let beside = |room: Pixels, shown: Pixels| (room - shown).max(px(0.0));
        let (start, end) = (self.start_room(button), self.end_room());
        match at {
            AtTheTop::Header => Insets { start: beside(start, self.shown.0), end: beside(end, self.shown.1) },
            AtTheTop::RightSidebar => Insets { start: px(0.0), end },
        }
    }

    fn corner_starts(self) -> Pixels {
        match self.buttons {
            WindowButtons::InTheCorner => WINDOW_BUTTONS_INSET + MACOS_BUTTONS_WIDTH + AFTER_MACOS_BUTTONS,
            WindowButtons::AtTheEnd | WindowButtons::Absent => WINDOW_BUTTONS_INSET,
        }
    }

    fn toggle_starts(self, button: Pixels) -> Pixels {
        match self.menus {
            MenusButton::Absent => self.corner_starts(),
            MenusButton::InTheCorner => self.corner_starts() + button + BETWEEN_THE_BUTTONS.size(),
        }
    }

    fn start_room(self, button: Pixels) -> Pixels {
        let toggle_end = self.toggle_starts(button) + button;
        if self.compact_hub { toggle_end + BETWEEN_THE_BUTTONS.size() + button } else { toggle_end }
    }

    fn end_room(self) -> Pixels {
        match self.buttons {
            WindowButtons::AtTheEnd => WINDOWS_BUTTONS_WIDTH,
            WindowButtons::InTheCorner | WindowButtons::Absent => px(0.0),
        }
    }
}

pub(crate) fn clearance(at: AtTheTop, window: &Window, cx: &App) -> Insets {
    Sides::of(cx).placed.clearance.of(at, CORNER_BUTTON.height(window))
}

pub(crate) fn placed_buttons(cx: &App) -> WindowButtons {
    Sides::of(cx).placed.clearance.buttons
}

pub(crate) fn corner_starts(cx: &App) -> Pixels {
    Sides::of(cx).placed.clearance.corner_starts()
}

pub(crate) fn toggle_starts(window: &Window, cx: &App) -> Pixels {
    Sides::of(cx).placed.clearance.toggle_starts(CORNER_BUTTON.height(window))
}

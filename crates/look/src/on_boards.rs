//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use gpui_kit::{AnyElement, App, IntoElement, Pixels, RenderOnce, SharedString, Window, px};

use crate::{BadgeKind, BarSize, ChipKind, ChipSize, ControlSize, KeyKind, PillKind, Reach, TopBar};

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// A piece built as it's drawn, so what it asks the window, such as its reach, is what the board draws it for.
#[derive(IntoElement)]
pub struct Undecided(Build);

impl Undecided {
    /// So another crate's `on_boards` builds its pieces the same way.
    pub fn new(build: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> Undecided {
        Undecided(Box::new(build))
    }
}

impl RenderOnce for Undecided {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// `handheld` on a handheld, and `desk`, the app's, at a desk, since no option here changes a desk's sizes.
fn by_reach(handheld: Pixels, desk: Pixels, window: &Window) -> Pixels {
    match Reach::of(window) {
        Reach::Desk => desk,
        Reach::Handheld => handheld,
    }
}

/// A small chip's height on a handheld, as both options that change a chip's height have it.
const SMALL_CHIP: Pixels = px(24.0);

/// A chip as tall as a small control, at either reach, and a small chip [`SMALL_CHIP`] on a handheld.
pub fn chip_as_small_control(kind: ChipKind, size: ChipSize, names: impl Into<SharedString>) -> Undecided {
    let chip = crate::chip(kind, size, names);
    Undecided::new(move |window, cx| {
        let handheld = match size {
            ChipSize::Regular => ControlSize::Small.height_at(Reach::Handheld),
            ChipSize::Small => SMALL_CHIP,
        };
        let height = by_reach(handheld, size.height(), window);
        chip.drawn(height, window, cx).into_any_element()
    })
}

/// A pill as tall as a small control, at either reach.
pub fn pill_as_small_control(kind: PillKind, value: impl IntoElement) -> Undecided {
    let pill = crate::pill(kind, value);
    Undecided::new(move |window, cx| {
        let height = ControlSize::Small.height(window);
        pill.drawn(height, window, cx).into_any_element()
    })
}

/// A chip taller on a handheld by as much as its text is, and a small chip [`SMALL_CHIP`].
pub fn chip_with_text(kind: ChipKind, size: ChipSize, names: impl Into<SharedString>) -> Undecided {
    let chip = crate::chip(kind, size, names);
    Undecided::new(move |window, cx| {
        let handheld = match size {
            ChipSize::Regular => px(29.0),
            ChipSize::Small => SMALL_CHIP,
        };
        let height = by_reach(handheld, size.height(), window);
        chip.drawn(height, window, cx).into_any_element()
    })
}

/// A pill taller on a handheld by as much as its text is.
pub fn pill_with_text(kind: PillKind, value: impl IntoElement) -> Undecided {
    let pill = crate::pill(kind, value);
    Undecided::new(move |window, cx| {
        let height = by_reach(px(28.0), crate::pills::HEIGHT, window);
        pill.drawn(height, window, cx).into_any_element()
    })
}

/// A badge taller on a handheld by as much as its text is, as both options that change a badge's height have it.
pub fn taller_badge(kind: BadgeKind, words: impl Into<SharedString>) -> Undecided {
    let badge = crate::badge(kind, words);
    Undecided::new(move |window, cx| {
        let height = by_reach(px(22.0), crate::badges::HEIGHT, window);
        badge.drawn(height, window, cx)
    })
}

/// A key taller on a handheld by as much as its text is.
pub fn grown_key(kind: KeyKind, binding: impl Into<SharedString>) -> Undecided {
    let key = crate::key(kind, binding);
    Undecided::new(move |window, cx| {
        let height = by_reach(px(19.0), crate::keys::HEIGHT, window);
        key.drawn(height, window, cx)
    })
}

/// A handheld's top bar 44 points tall with its line, as every other bar is, so its row and the squares it holds are
/// 43.
pub fn top_bar_with_its_line(bar: TopBar) -> Undecided {
    Undecided::new(move |window, cx| {
        let row = by_reach(px(43.0), BarSize::Regular.height(window), window);
        let square = (Reach::of(window) == Reach::Handheld).then_some(row);
        bar.drawn(row, square, window, cx)
    })
}

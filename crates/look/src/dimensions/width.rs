use gpui_kit::{Rems, Window};

use super::DrawnFor;

/// How much room a window's layout has, which decides the layout. A component asks the window for it, with
/// [`Width::of`], and part of a window can be drawn for another, with [`DrawnFor::around`]. It's the window's, so it
/// changes as the window is resized, as a foldable opens or as a tablet shares its screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Width {
    /// A phone's, or a foldable's that's closed.
    Compact,
    /// A tablet's, or a foldable's that's open.
    Regular,
    /// The desktop's sidebar, chat and changes side by side.
    Wide,
}

impl Width {
    pub const ALL: [Width; 3] = [Width::Compact, Width::Regular, Width::Wide];

    /// What it's called, such as where a board shows what's drawn for it.
    pub const fn name(self) -> &'static str {
        match self {
            Width::Compact => "compact",
            Width::Regular => "regular",
            Width::Wide => "wide",
        }
    }

    /// The narrowest a window of this width is. It's in rems, so a layout has room for as many words at every reach,
    /// and a handheld's bigger text is given a narrower layout than a desk's at the same size.
    pub const fn narrowest(self) -> Rems {
        match self {
            Width::Compact => Rems(0.0),
            Width::Regular => Rems(40.0),
            Width::Wide => Rems(64.0),
        }
    }

    /// The width of a window `across` rems wide.
    pub fn fits(across: f32) -> Width {
        let mut widest = Width::ALL.into_iter().filter(|width| width.narrowest().0 <= across);
        widest.next_back().unwrap_or(Width::Compact)
    }

    /// The width what's being drawn in `window` is for: the nearest [`DrawnFor::around`]'s, or else the one the
    /// window's size fits, in the rem it's drawn at.
    pub fn of(window: &Window) -> Width {
        window
            .context::<Width>()
            .copied()
            .unwrap_or_else(|| Width::fits(window.viewport_size().width / window.rem_size()))
    }
}

impl DrawnFor for Width {
    fn drawing<R>(self, window: &mut Window, step: impl FnOnce(&mut Window) -> R) -> R {
        window.with_context(self, step)
    }
}

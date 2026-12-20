use crate::named::named;
use crate::space::Space;

named! {
    /// What a bar holds, which says how far in from its ends that starts and ends. [`crate::bar`] makes one of a kind.
    BarKind {
        /// What's said of what's under it and what's done about it, such as the workspace's header.
        Words,
        /// A row of tabs, a little in from its start, so each tab's name starts where a bar's words do.
        Tabs,
    }
}

impl BarKind {
    /// A button's room in from it, whatever it holds.
    pub const END: Space = Space::Medium;

    /// A bar that draws itself takes this too, such as the one under an image's comparison.
    pub fn start(self) -> Space {
        match self {
            BarKind::Words => Space::Large,
            BarKind::Tabs => Space::XSmall,
        }
    }

    pub(super) fn gap(self) -> Space {
        match self {
            BarKind::Words => Space::Small,
            BarKind::Tabs => Space::XSmall,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        let px = |space: Space| format!("{}px", f32::from(space.size()));
        [format!("{self:?}"), px(self.start()), px(Self::END)]
    }
}

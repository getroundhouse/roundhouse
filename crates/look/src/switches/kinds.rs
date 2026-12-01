use crate::named::named;

named! {
    /// How a switch is drawn, by where it is.
    SwitchKind {
        /// Its segments small, on a raised track as tall as a regular button, such as the diff's views.
        Tracked,
        /// Its segments regular borderless buttons, such as the image comparison's.
        Trackless,
    }
}

impl SwitchKind {
    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}

use crate::named::named;

named! {
    /// How a key is shown, by where it is.
    KeyKind {
        /// On a small raised key of its own, set beside what it does, such as `⌘ F` at the end of Settings' search.
        Capped,
        /// Written as text, such as the Return after the words of the button it presses.
        Plain,
    }
}

impl KeyKind {
    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}

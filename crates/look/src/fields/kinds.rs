use crate::named::named;

named! {
    /// How a field is drawn, by where it is.
    FieldKind {
        /// On its own, such as a dialog's or Settings' search.
        Boxed,
        /// Set in something that frames it already, such as the find bar's.
        Bare,
    }
}

impl FieldKind {
    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}

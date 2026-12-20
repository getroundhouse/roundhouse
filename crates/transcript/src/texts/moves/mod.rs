//! A text is kept by what it's known by, which stays the same as it moves, as a reply does from being written to its
//! record. So it's drawn at once from what it was parsed as, and a selection that names it stays in it.
//!
//! The end of the chat keeps what it drew and doesn't draw now until it's drawn in the row of its record, which can
//! come after, since the hub sends what's written as it comes and the record once it's stored. It keeps only the few it
//! drew most recently, since a reply stopped before it was recorded never is, and it can't let go of them at the turn's
//! end, which can come before the record's row is drawn.

#[cfg(test)]
mod tests;

mod drawing;

pub(super) use drawing::Places;

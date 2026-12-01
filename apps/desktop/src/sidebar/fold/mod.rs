//! Nothing here keeps time: what comes after a folding project is sent to its place as any line that moves is, by
//! [`Places`](crate::reorder::Places), and the fold is wherever that has got to, so the two can't come apart, and a
//! fold turned back partway goes on from where it was.

#[cfg(test)]
mod tests;

mod folding;
pub(super) use folding::{Drawn, Fold, Laid, folds, lay, rests};

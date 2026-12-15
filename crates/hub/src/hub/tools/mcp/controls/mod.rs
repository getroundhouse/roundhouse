//! A change returns only the subject of the call. In particular, closing an unused
//! chat can delete it, and its last record can still hold an unsent draft.

mod calls;
mod schemas;

pub(super) use schemas::{Control, definitions};

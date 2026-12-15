//! Return the subject and when a deferred archive takes effect. Closing an unused chat can delete it,
//! and its last record can still hold an unsent draft.

mod calls;
mod schemas;

pub(super) use schemas::{Control, definitions};

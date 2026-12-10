use std::fmt;
use std::sync::Arc;

use crate::id::Id;

/// Draws one element of a board alone at a handheld's sizes, as a PNG, or says why it couldn't. A process draws at one
/// reach, so whatever holds a board at a desk's sizes has another process draw each part that's `.handheld()`, as the
/// `boards` program does by running itself.
#[derive(Clone)]
pub struct Handheld(Arc<Draws>);

/// The element's PNG, or why there's none.
type Draws = dyn Fn(&Id) -> Result<Vec<u8>, String> + Send + Sync;

impl Handheld {
    pub fn new(draw: impl Fn(&Id) -> Result<Vec<u8>, String> + Send + Sync + 'static) -> Self {
        Handheld(Arc::new(draw))
    }

    pub(crate) fn drawn(&self, id: &Id) -> Result<Vec<u8>, String> {
        (self.0)(id)
    }
}

impl fmt::Debug for Handheld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handheld").finish_non_exhaustive()
    }
}

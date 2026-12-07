//! Finding whether the model runs on this device, on a separate thread, as [`super::RunsHere::FoundOnAThread`] says.

use std::sync::{Arc, Weak};

use super::following::{Model, Shared};
use crate::DoesntRunHere;

pub(super) const THREAD: &str = "dictation-runs-here";

/// The thread tells the model what it found, and the model then follows the choice, which may have been made meanwhile.
pub(super) fn start(
    shared: &Arc<Shared>,
    find: Arc<dyn Fn() -> Result<(), DoesntRunHere> + Send + Sync>,
) -> std::io::Result<()> {
    let shared: Weak<Shared> = Arc::downgrade(shared);
    std::thread::Builder::new().name(THREAD.to_string()).spawn(move || {
        let found = find();
        if let Some(model) = Model::from(&shared) {
            model.found(&mut model.shared.state.lock(), found);
        }
    })?;
    Ok(())
}

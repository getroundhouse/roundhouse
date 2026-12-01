//! The model's download, on a thread of its own, which says how far it has got as it goes.

use std::ops::ControlFlow;
use std::sync::Arc;

use models::{Fetched, Progress};

use super::following::{Model, Shared};
use super::readiness::Failure;

/// How much more has to come before progress is told again, so telling doesn't cost more than reading.
const TELL_EVERY_BYTES: u64 = 4 << 20;

/// Downloads the model's files that aren't here, on a thread of its own, for `attempt`. It stops at its next read once
/// another attempt has begun, or every clone of the model has gone, keeping what's come of a file for next time. Once
/// every file is here it loads the model, or says the download failed.
pub(super) fn start(shared: &Arc<Shared>, attempt: u64) -> std::io::Result<()> {
    let setup = &shared.setup;
    let (files, dir, from) = (setup.files, setup.dir.clone(), setup.from.clone());
    let shared = Arc::downgrade(shared);
    std::thread::Builder::new().name("dictation-download".to_string()).spawn(move || {
        let mut last_told: Option<u64> = None;
        let mut progress = |now: Progress| {
            let Some(model) = Model::from(&shared) else { return ControlFlow::Break(()) };
            let Some(mut state) = model.state_for(attempt) else { return ControlFlow::Break(()) };
            let finished = now.done_bytes == now.total_bytes;
            if last_told.is_none_or(|was| finished || now.done_bytes >= was + TELL_EVERY_BYTES) {
                last_told = Some(now.done_bytes);
                model.set_progress(&mut state, now);
            }
            ControlFlow::Continue(())
        };
        let ended = files.download(&dir, &from, &mut progress);
        let Some(model) = Model::from(&shared) else { return };
        let Some(mut state) = model.state_for(attempt) else { return };
        match ended {
            Ok(Fetched::Stopped) => {}
            Ok(Fetched::Done) => {
                model.reread_whats_on_disk(&mut state);
                model.load(&mut state);
            }
            Err(e) => {
                model.reread_whats_on_disk(&mut state);
                model.fail(&mut state, Failure::Download(e));
            }
        }
    })?;
    Ok(())
}

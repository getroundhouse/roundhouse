//! Loading the model, on the thread that hears what's dictated: as it's turned on, and again for the next recording
//! once it has been let go of.

use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::following::{Model, Shared};
use super::readiness::{Failure, Readiness};
use super::setup::KEEP_FOR;
use crate::{Dictation, Engine, EngineError};

/// How the model is loaded from its files' folder: the real model, or a test's.
pub type Load = Arc<dyn Fn(&Path) -> Result<Box<dyn Engine>, EngineError> + Send + Sync>;

/// Starts the thread that hears what's dictated, for `attempt`, and has it load the model now. A thread of its own
/// waits for that, and says the model is ready, or why it isn't, unless another attempt has begun since.
pub(super) fn start(shared: &Arc<Shared>, attempt: u64) -> std::io::Result<Dictation> {
    let (load, dir) = (shared.setup.load.clone(), shared.setup.files.dir(&shared.setup.dir));
    let dictation = Dictation::start(move || timed(&load, &dir), KEEP_FOR)?;
    let prepared = dictation.prepare();
    let shared: Weak<Shared> = Arc::downgrade(shared);
    std::thread::Builder::new().name("dictation-prepare".to_string()).spawn(move || {
        let prepared = prepared.recv().unwrap_or_else(|_| Err(EngineError("the thread that loads it stopped".into())));
        let Some(model) = Model::from(&shared) else { return };
        let Some(mut state) = model.state_for(attempt) else { return };
        match prepared {
            Ok(()) => model.set(&mut state, Readiness::Ready),
            Err(e) => model.fail(&mut state, Failure::Prepare(e)),
        }
    })?;
    Ok(dictation)
}

/// Loads the model, and logs how long it took, which is under a second unless Core ML compiles it. A failure is left to
/// whatever asked for the model, which logs it.
pub(super) fn timed(load: &Load, dir: &Path) -> Result<Box<dyn Engine>, EngineError> {
    let started = Instant::now();
    let engine = load(dir)?;
    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(name: "dictation.model_loaded", took_ms, "The model loaded");
    Ok(engine)
}

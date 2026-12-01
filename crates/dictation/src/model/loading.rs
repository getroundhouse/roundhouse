//! Loading the model, on the thread that hears what's dictated: as it's turned on, and again for the next recording
//! once it has been let go of.

use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::following::{Model, Shared};
use super::setup::KEEP_FOR;
use crate::{Dictation, Engine, EngineError};

/// How the model is loaded from its files' folder: the real model, or a test's.
pub type Load = Arc<dyn Fn(&Path) -> Result<Box<dyn Engine>, EngineError> + Send + Sync>;

/// Starts the thread that hears what's dictated, as the model's `load`th load, and has it load the model now. A thread
/// of its own waits for that, and tells the model, which says it's ready, or why it isn't, if it still wants that
/// load.
pub(super) fn start(shared: &Arc<Shared>, load: u64) -> std::io::Result<Dictation> {
    let (loader, dir) = (shared.setup.load.clone(), shared.setup.files.dir(&shared.setup.dir));
    let dictation = Dictation::start(move || timed(&loader, &dir), KEEP_FOR)?;
    let prepared = dictation.prepare();
    let shared: Weak<Shared> = Arc::downgrade(shared);
    std::thread::Builder::new().name("dictation-prepare".to_string()).spawn(move || {
        let prepared = prepared.recv().unwrap_or_else(|_| Err(EngineError("the thread that loads it stopped".into())));
        let Some(model) = Model::from(&shared) else { return };
        let let_go = model.loaded(&mut model.shared.state.lock(), load, prepared);
        drop(let_go);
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

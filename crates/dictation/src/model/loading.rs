use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::following::{Model, Shared};
use super::setup::KEEP_FOR;
use crate::{Dictation, Engine, EngineError};

pub type Load = Arc<dyn Fn(&Path) -> Result<Box<dyn Engine>, EngineError> + Send + Sync>;

/// Has the thread load the model now. Another thread waits for that, and tells the model, if it still wants that
/// load.
pub(super) fn start(shared: &Arc<Shared>, load: u64) -> std::io::Result<Dictation> {
    let (loader, dir) = (shared.setup.load.clone(), shared.setup.files.dir(&shared.setup.dir));
    let dictation = Dictation::start(move || retrying_once(&loader, &dir), KEEP_FOR)?;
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

/// A failed load is tried once more before it's said, since the system can stop Core ML's compile of the model
/// partway, and the next load goes on from what was compiled. The failure that's recovered from is logged, since
/// nothing else says it, and one that isn't is left to whatever asked for the model, which logs it.
pub(super) fn retrying_once(load: &Load, dir: &Path) -> Result<Box<dyn Engine>, EngineError> {
    timed(load, dir).or_else(|error| {
        tracing::warn!(name: "dictation.model_load_retried", %error, "The model couldn't load, so it's loading again");
        timed(load, dir)
    })
}

fn timed(load: &Load, dir: &Path) -> Result<Box<dyn Engine>, EngineError> {
    let started = Instant::now();
    let engine = load(dir)?;
    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(name: "dictation.model_loaded", took_ms, "The model loaded");
    Ok(engine)
}

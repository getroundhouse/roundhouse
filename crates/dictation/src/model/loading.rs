use std::path::Path;
use std::sync::{Arc, Weak};

use opentelemetry::trace::{Status, TraceContextExt as _, Tracer as _};
use opentelemetry::{Context, KeyValue, global};

use super::following::{Model, Shared};
use super::setup::KEEP_FOR;
use crate::{Dictation, Engine, EngineError};

pub type Load = Arc<dyn Fn(&Path) -> Result<Box<dyn Engine>, EngineError> + Send + Sync>;

pub(super) fn start(shared: &Arc<Shared>, load: u64) -> std::io::Result<Dictation> {
    let (loader, dir) = (shared.setup.load.clone(), shared.setup.files.dir(&shared.setup.dir));
    let model = Arc::downgrade(shared);
    // After the engine has been idle, a reload belongs to the recording that needs it.
    let mut preparation = Some(Context::current());
    let dictation = Dictation::start(
        move || {
            let _active = preparation.take().map(Context::attach);
            retrying_once(&loader, &dir, &model)
        },
        KEEP_FOR,
    )?;
    let prepared = dictation.prepare();
    let shared = Arc::downgrade(shared);
    std::thread::Builder::new().name("dictation-prepare".to_string()).spawn(move || {
        let prepared = prepared.recv().unwrap_or_else(|_| Err(EngineError("the thread that loads it stopped".into())));
        let Some(model) = Model::from(&shared) else { return };
        let let_go = model.loaded(&mut model.shared.state.lock(), load, prepared);
        drop(let_go);
    })?;
    Ok(dictation)
}

/// Core ML can resume a compile the system interrupted. The caller logs a final failure.
pub(super) fn retrying_once(load: &Load, dir: &Path, model: &Weak<Shared>) -> Result<Box<dyn Engine>, EngineError> {
    global::tracer("dictation").in_span("dictation.model.load", |context| {
        let context = Arc::new(context);
        if let Some(shared) = model.upgrade() {
            shared.state.lock().diagnostics.loading(&context);
        }
        let first = load(dir);
        context.span().set_attribute(KeyValue::new("dictation.retries", i64::from(first.is_err())));
        let Err(error) = first else { return first };
        context.span().add_event("dictation.model_load_retried", vec![]);
        tracing::warn!(name: "dictation.model_load_retried", %error, "The model couldn't load, so it's loading again");
        load(dir).inspect_err(|_| context.span().set_status(Status::error("load")))
    })
}

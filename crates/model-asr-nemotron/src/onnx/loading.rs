use std::path::Path;

use super::part::OnnxPart;
use super::runtime::Runtime;
use crate::EngineError;
use crate::files::onnx::Precision;
use crate::files::{TRANSDUCER, VOCABULARY};
use crate::parts::{Encoders, Parts};
use crate::transducer::RustTransducer;
use crate::vocab::Vocabulary;
use crate::weights::Weights;
use crate::windows::Window;

/// The engine's parts and its vocabulary, from the export in `dir`, with its encoder at `precision`.
pub(crate) fn load(
    dir: &Path,
    precision: Precision,
    runtime: &Runtime,
    window: Window,
) -> Result<(Parts, Vocabulary), EngineError> {
    let encoder = Box::new(OnnxPart::load(&dir.join(precision.file()), runtime)?);
    let transducer = Box::new(RustTransducer::new(Weights::from_safetensors(&dir.join(TRANSDUCER.path))?)?);
    let parts = Parts { encoders: Encoders::Windowed { encoder, window }, transducer };
    Ok((parts, Vocabulary::read(&dir.join(VOCABULARY.path))?))
}

use std::path::Path;

use super::part::OnnxPart;
use super::runtime::Runtime;
use crate::EngineError;
use crate::parts::{Encoders, Parts};
use crate::transducer::RustTransducer;
use crate::vocab::Vocabulary;
use crate::weights::Weights;
use crate::windows::Window;

/// In the directory the ONNX engine loads from, as the export's contract names them. The encoder is the export's 8-bit
/// one, the fastest on a CPU, as `docs/decisions/dictation-model-from-our-export.md` says.
const ENCODER: &str = "onnx/encoder-int8.onnx";
const WEIGHTS: &str = "transducer.safetensors";
const VOCABULARY: &str = "vocab.json";

/// The engine's parts and its vocabulary, from the export in `dir`.
pub(crate) fn load(dir: &Path, runtime: &Runtime, window: Window) -> Result<(Parts, Vocabulary), EngineError> {
    let encoder = Box::new(OnnxPart::load(&dir.join(ENCODER), runtime)?);
    let transducer = Box::new(RustTransducer::new(Weights::from_safetensors(&dir.join(WEIGHTS))?)?);
    let parts = Parts { encoders: Encoders::Windowed { encoder, window }, transducer };
    Ok((parts, Vocabulary::read(&dir.join(VOCABULARY))?))
}

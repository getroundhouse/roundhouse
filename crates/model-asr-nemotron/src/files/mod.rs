//! The model's files for each runtime, each a revision on Hugging Face, pinned so what's downloaded is what was
//! measured. The model is under the OpenMDW-1.1 licence, so the app downloads it rather than pass it on.

pub(crate) mod core_ml;
pub(crate) mod onnx;
mod shared;

pub(crate) use shared::{REPOSITORY, REVISION, TRANSDUCER, VOCABULARY};

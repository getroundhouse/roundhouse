//! The export's ONNX encoder, one for live and final text, which ONNX Runtime runs. Windows and Linux run it, and
//! Apple's systems only for tests and the speech eval.

mod inputs;
mod loading;
mod part;
mod runtime;

pub(crate) use loading::load;
pub use runtime::Runtime;

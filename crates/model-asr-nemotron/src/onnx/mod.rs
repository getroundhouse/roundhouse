//! The ONNX export of the model: one encoder for live and final text, which ONNX Runtime runs, and the decoder's and
//! joint's weights in a `.safetensors` file. Windows and Linux run it, and Apple's systems only for tests and the
//! speech eval.

mod inputs;
mod loading;
mod part;
mod runtime;
mod weights;

pub(crate) use loading::load;
pub use runtime::Runtime;

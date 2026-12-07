//! NVIDIA's nemotron-labs-unified-asr-0.6b, which turns speech into text on this device, and its pinned files. It also
//! holds the [`Engine`] trait that `dictation` hears through, and the types the trait takes: [`Samples`], [`Language`]
//! and [`Hints`]. It knows nothing of recordings, pauses or the microphone, so it needs no crate of ours but `models`.

#![warn(clippy::wildcard_enum_match_arm)]

mod attention;
#[cfg(any(target_os = "macos", target_os = "ios", test))]
mod blob;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod coreml;
mod decoding;
mod encoding;
mod engine;
mod files;
mod half;
mod hearing;
mod hints;
mod language;
#[cfg(any(target_os = "macos", target_os = "ios", test))]
mod layout;
mod linear;
mod live;
mod mel;
#[cfg(target_os = "ios")]
mod memory;
#[cfg(test)]
mod npy;
#[cfg(any(not(any(target_os = "macos", target_os = "ios")), feature = "testing"))]
mod onnx;
mod parts;
mod prompt;
#[cfg(any(test, feature = "testing"))]
mod remembering;
mod samples;
#[cfg(test)]
mod stand_in;
mod transducer;
mod vocab;
mod weights;
mod windows;

pub use engine::{HINT_BOOST, MODEL, Nemotron, OLDEST_MACOS, runs_here};
pub use files::onnx::Precision;
pub use hearing::{Engine, EngineError, Heard, Listening};
pub use hints::{Hint, Hints};
pub use language::Language;
#[cfg(any(not(any(target_os = "macos", target_os = "ios")), feature = "testing"))]
pub use onnx::Runtime;
pub use samples::{SAMPLE_RATE, Samples};
pub use windows::Window;

mod blob;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod coreml;
mod decoding;
mod engine;
mod files;
mod language;
mod linear;
mod live;
mod mel;
#[cfg(target_os = "ios")]
mod memory;
mod parts;
#[cfg(any(test, feature = "testing"))]
mod remembering;
#[cfg(test)]
mod stand_in;
mod transducer;
mod vocab;
mod windows;

pub use engine::{HINT_BOOST, Nemotron, OLDEST_MACOS, runs_here};
pub use files::MODEL;

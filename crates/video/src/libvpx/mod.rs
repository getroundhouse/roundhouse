mod decoder;
mod ffi;

pub(crate) use decoder::{Codec, Decoder};
pub use decoder::{DecodeError, LibvpxError};

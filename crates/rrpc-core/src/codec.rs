use minicbor::{Decode, Decoder, Encode};

use crate::{Error, Result};

pub trait Message: Encode<()> + for<'a> Decode<'a, ()> + Send + 'static {}
impl<T> Message for T where T: Encode<()> + for<'a> Decode<'a, ()> + Send + 'static {}

pub fn encode<T: Encode<()>>(value: T) -> Result<Vec<u8>> {
    minicbor::to_vec(value).map_err(|_| Error::Malformed)
}

/// Reject trailing data so two peers cannot disagree about the end of a message.
pub fn decode<'a, T: Decode<'a, ()>>(bytes: &'a [u8]) -> Result<T> {
    let mut decoder = Decoder::new(bytes);
    let value = decoder.decode().map_err(|_| Error::Malformed)?;
    if decoder.position() != bytes.len() {
        return Err(Error::Malformed);
    }
    Ok(value)
}

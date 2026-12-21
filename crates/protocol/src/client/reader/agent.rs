//! Agent payloads with arbitrary JSON, such as MCP input, keep their recorded representation.
use rrpc::minicbor::{Decoder, Encoder, decode as input, encode as output};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) fn encode<T: Serialize, C, W: output::Write>(
    value: &T,
    e: &mut Encoder<W>,
    _: &mut C,
) -> Result<(), output::Error<W::Error>> {
    let bytes = serde_json::to_vec(value).map_err(output::Error::custom)?;
    e.bytes(&bytes)?;
    Ok(())
}

pub(crate) fn decode<T: DeserializeOwned, C>(d: &mut Decoder<'_>, _: &mut C) -> Result<T, input::Error> {
    serde_json::from_slice(d.bytes()?).map_err(input::Error::custom)
}

use serde_json::Value;

use super::{Code, Reply};

/// The HTTP reply travels as a whole so the relay needn't understand new methods or error codes.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    #[n(1)]
    pub status: u16,
    #[n(2)]
    #[cbor(with = "json_text")]
    pub body: Option<Value>,
}

mod json_text {
    use rrpc::minicbor::{Decode, Decoder, Encode, Encoder, decode as input, encode as output};
    use serde_json::Value;

    #[expect(clippy::ref_option, reason = "the derive passes a reference to the field")]
    pub(super) fn encode<C, W: output::Write>(
        body: &Option<Value>,
        encoder: &mut Encoder<W>,
        ctx: &mut C,
    ) -> Result<(), output::Error<W::Error>> {
        body.as_ref().map(Value::to_string).encode(encoder, ctx)
    }

    pub(super) fn decode<C>(decoder: &mut Decoder<'_>, ctx: &mut C) -> Result<Option<Value>, input::Error> {
        let text = Option::<&str>::decode(decoder, ctx)?;
        text.map(serde_json::from_str).transpose().map_err(|error| input::Error::message(error.to_string()))
    }
}

impl From<Reply> for Response {
    fn from(reply: Reply) -> Self {
        let Reply::Answer(answer) = reply else { return Self { status: 202, body: None } };
        let status = match answer.outcome.as_ref().err().map(|e| e.code) {
            Some(Code::Parse | Code::InvalidRequest | Code::HeaderMismatch | Code::UnsupportedVersion) => 400,
            Some(Code::MethodNotFound) => 404,
            None | Some(Code::InvalidParams | Code::Internal | Code::MissingCapability) => 200,
        };
        Self { status, body: Some(answer.to_json()) }
    }
}

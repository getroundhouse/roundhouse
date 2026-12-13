use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Code, Reply};

/// The HTTP reply travels as a whole so the relay needn't understand new methods or error codes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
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

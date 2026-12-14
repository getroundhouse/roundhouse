use std::io;

use protocol::model::{AgentLogin, LoginToken};
use tool_sign_in::chatgpt::Session;

use super::PlanAccess;
use crate::login_files::{LoginSecret, Stored};

/// Existing pasted tokens are text without control characters. The zero byte keeps a session apart even from a
/// token that looks like JSON. Leave a file in a later format for the build that wrote it.
const SESSION: &[u8] = b"\0chatgpt-1\n";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Secret {
    Token(LoginToken),
    ChatGpt(Box<Session>),
}

impl Secret {
    /// The worker may see the access token but never the refresh token or the ID token.
    pub(super) fn for_worker(self) -> (AgentLogin, Option<i64>) {
        match self {
            Self::Token(token) => (AgentLogin { token }, None),
            Self::ChatGpt(plan) => {
                let PlanAccess { token, expires_at_ms } = PlanAccess::of(&plan);
                (AgentLogin { token }, Some(expires_at_ms))
            }
        }
    }
}

impl LoginSecret for Secret {
    const DIR: &'static str = protocol::paths::LOGINS_DIR;

    fn to_bytes(&self) -> io::Result<Vec<u8>> {
        match self {
            Self::Token(token) => Ok(token.as_str().as_bytes().to_vec()),
            Self::ChatGpt(session) => {
                let mut data = SESSION.to_vec();
                serde_json::to_writer(&mut data, session)?;
                Ok(data)
            }
        }
    }

    fn from_bytes(bytes: Vec<u8>) -> io::Result<Stored<Self>> {
        if let Some(data) = bytes.strip_prefix(SESSION) {
            return Ok(Stored::Secret(Self::ChatGpt(serde_json::from_slice(data)?)));
        }
        if bytes.starts_with(&[0]) {
            return Ok(Stored::Newer);
        }
        Ok(String::from_utf8(bytes).map_or(Stored::Nothing, |text| Stored::Secret(Self::Token(LoginToken::new(text)))))
    }
}

use std::error::Error;
use std::fmt;

use protocol::client::mcp_oauth::OAuthErrorCode;
use protocol::client::{ApiError, ErrorCode, error_chain};

use crate::NotFetched;

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("couldn't reach {host}")]
    Unanswered {
        host: String,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("{host} didn't answer in time")]
    TimedOut { host: String },
    /// A 429 or a 5xx, which may pass.
    #[error("{host} answered {status}")]
    Busy { host: String, status: u16 },
    #[error("{host} answered {status}")]
    Answered { host: String, status: u16 },
    #[error("{host} answered with {what}")]
    Unreadable { host: String, what: &'static str },
    #[error("Roundhouse doesn't fetch from {host}, since {why}")]
    NotFetched { host: String, why: NotFetched },
    /// The authorization server at `asked` says it's another, whose host is `host` where it named an address.
    #[error("the authorization server {asked} says it's {}", .host.as_deref().unwrap_or("another"))]
    OtherIssuer { asked: String, host: Option<String> },
    #[error("what came back isn't of this sign-in")]
    WrongState,
    #[error("what came back isn't from the authorization server that was asked")]
    WrongIssuer,
    #[error("the sign-in was refused")]
    RefusedByPerson,
    #[error("the authorization server refused the sign-in: {0}")]
    RefusedAtPage(OauthError),
    #[error("the authorization server gave no tokens: {0}")]
    NoTokens(OauthError),
    #[error("the system gave no randomness")]
    NoRandomness,
}

const LONGEST_SHOWN: usize = 200;

/// The host and port of the address a server `said`, or `None` if it isn't one. Only a host is shown, since it can't
/// hold a sentence a server could pass off as Roundhouse's.
pub(crate) fn host_of(said: &str) -> Option<String> {
    let url = url::Url::parse(said).ok()?;
    let host = url.host_str().filter(|host| !host.is_empty())?;
    let host = url.port().map_or_else(|| host.to_string(), |port| format!("{host}:{port}"));
    Some(host.chars().take(LONGEST_SHOWN).collect())
}

/// A provider can refuse sign-in without naming a usable code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OauthError(Option<OAuthErrorCode>);

impl OauthError {
    pub fn new(said: &str) -> Self {
        Self(OAuthErrorCode::parse(said))
    }

    pub fn into_code(self) -> Option<OAuthErrorCode> {
        self.0
    }

    pub(crate) fn code(&self) -> Option<&str> {
        self.0.as_ref().map(OAuthErrorCode::as_str)
    }

    pub fn is_invalid_client(&self) -> bool {
        matches!(self.code(), Some("invalid_client" | "invalid_client_id" | "bad_client_secret"))
    }
}

impl Failure {
    pub fn is_invalid_client(&self) -> bool {
        match self {
            Failure::NoTokens(error) | Failure::RefusedAtPage(error) => error.is_invalid_client(),
            Failure::Unanswered { .. }
            | Failure::TimedOut { .. }
            | Failure::Busy { .. }
            | Failure::Answered { .. }
            | Failure::Unreadable { .. }
            | Failure::NotFetched { .. }
            | Failure::OtherIssuer { .. }
            | Failure::WrongState
            | Failure::WrongIssuer
            | Failure::RefusedByPerson
            | Failure::NoRandomness => false,
        }
    }
}

impl fmt::Display for OauthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code().unwrap_or("an error it didn't name"))
    }
}

impl From<Failure> for ApiError {
    fn from(failure: Failure) -> Self {
        let code = match &failure {
            Failure::Unanswered { .. } | Failure::TimedOut { .. } | Failure::Busy { .. } => ErrorCode::Unavailable,
            Failure::Answered { .. }
            | Failure::Unreadable { .. }
            | Failure::NotFetched { .. }
            | Failure::OtherIssuer { .. }
            | Failure::WrongState
            | Failure::WrongIssuer
            | Failure::RefusedByPerson
            | Failure::RefusedAtPage(_)
            | Failure::NoTokens(_) => ErrorCode::InvalidRequest,
            Failure::NoRandomness => ErrorCode::Internal,
        };
        ApiError::new(code, error_chain(&failure))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_host_of_what_a_server_says_is_shown_and_nothing_of_what_isnt_an_address() {
        let cases = [
            ("https://other.example/mcp?a=b#c", Some("other.example")),
            ("https://Other.Example:8443/", Some("other.example:8443")),
            ("https://other.example:443/", Some("other.example")),
            ("https://bücher.example/", Some("xn--bcher-kva.example")),
            ("http://user:secret@10.0.0.1/", Some("10.0.0.1")),
            ("Sign in at evil.example instead", None),
            ("mailto:someone@other.example", None),
            ("", None),
        ];
        for (said, host) in cases {
            assert_eq!(host_of(said).as_deref(), host, "{said}");
        }
    }
}

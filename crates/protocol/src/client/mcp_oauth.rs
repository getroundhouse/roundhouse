//! Project registrations are shared. Each sign-in, permission set and grant belongs to one server.
//! Only the device that started an attempt can supply its callback.

use std::time::Duration;

use rrpc::minicbor::{Decoder, decode};

use super::tool_sign_ins::{REDIRECT_PORTS, ToolSignInPage, ToolSignInReturned, redirect};
use crate::model::{ProjectId, Rev, ToolServerId, ToolSignInId};

crate::tokens!(
    #[rrpc::message(transparent)]
    ClientSecret,
);

/// Only one URI is shown when someone registers their app. Trying the next free port would change it.
pub fn registered_redirect() -> String {
    redirect(REDIRECT_PORTS[0])
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub server: ToolServerId,
    #[n(3)]
    pub name: String,
    #[n(4)]
    pub url: String,
    /// Absent for a new server.
    #[n(5)]
    pub existing: Option<Rev>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    #[n(1)]
    pub issuer: String,
    #[n(2)]
    pub client_id: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    #[n(1)]
    pub registration: Registration,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub has_secret: bool,
    #[n(4)]
    pub servers: Vec<ToolServerId>,
    #[n(5)]
    pub revision: Rev,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    #[n(1)]
    ClientDocument,
    #[n(2)]
    Dynamic,
    #[n(3)]
    Registered,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    #[n(1)]
    pub issuer: String,
    #[n(2)]
    pub setup: Setup,
    #[n(3)]
    pub clients: Vec<Saved>,
    #[n(4)]
    pub offered: Vec<String>,
    #[n(5)]
    pub required: Vec<String>,
    #[n(6)]
    pub selected: Vec<String>,
    #[n(7)]
    pub current: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    #[n(1)]
    Automatic,
    #[n(2)]
    Saved {
        #[n(1)]
        client_id: String,
        #[n(2)]
        revision: Rev,
    },
    #[n(3)]
    New {
        #[n(1)]
        client_id: String,
        #[n(2)]
        name: String,
        #[n(3)]
        secret: Option<ClientSecret>,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Begin {
    #[n(1)]
    pub id: ToolSignInId,
    #[n(2)]
    pub target: Target,
    /// Checked again against fresh discovery before using any credential.
    #[n(3)]
    pub issuer: String,
    #[n(4)]
    pub client: Selection,
    #[n(5)]
    pub scopes: Vec<String>,
    #[n(6)]
    pub redirect: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finish {
    #[n(1)]
    pub id: ToolSignInId,
    #[n(2)]
    pub returned: ToolSignInReturned,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manage {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub registration: Registration,
    #[n(3)]
    pub revision: Rev,
    #[n(4)]
    pub change: Change,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    #[n(1)]
    Rename(#[n(1)] String),
    #[n(2)]
    Replace {
        #[n(1)]
        secret: ClientSecret,
        /// The membership behind the confirmed count, checked under the same lock as the write.
        #[n(2)]
        confirmed: Vec<ToolServerId>,
    },
    #[n(3)]
    Remove,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clients {
    #[n(1)]
    List(#[n(1)] Vec<Saved>),
    #[n(2)]
    Failed(#[n(1)] Problem),
}

/// Only the distinction needed to recover goes to the desktop. Provider text can contain credentials.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    #[n(1)]
    Changed,
    #[n(2)]
    CheckServer,
    #[n(3)]
    CheckName,
    #[n(4)]
    CheckSecret,
    #[n(5)]
    MissingSecret,
    #[n(6)]
    ReviewIssuer,
    #[n(7)]
    ReviewPermissions,
    #[n(8)]
    StartAgain,
    #[n(9)]
    ProjectMissing,
    #[n(10)]
    CheckClient,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Review {
    #[n(1)]
    Settings(#[n(1)] Settings),
    #[n(2)]
    NoSignIn,
    #[n(3)]
    Unverified,
    #[n(4)]
    NoPkce,
    #[n(5)]
    Failed(#[n(1)] Problem),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Started {
    #[n(1)]
    Page(#[n(1)] ToolSignInPage),
    #[n(2)]
    RegistrationRequired,
    #[n(3)]
    Failed(#[n(1)] Problem),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finished {
    #[n(1)]
    SignedIn(#[n(1)] ToolServerId),
    #[n(2)]
    RejectedClient,
    #[n(3)]
    Declined,
    #[n(4)]
    /// Older desktops use the recovery alone. Only a short OAuth identifier can accompany it.
    Failed(#[n(1)] Problem, #[n(2)] Option<OAuthErrorCode>),
}

/// Only the short identifier from `error` can be shown. Descriptions and URLs can contain credentials.
#[rrpc::message(transparent)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthErrorCode(#[cbor(decode_with = "validated")] String);

impl OAuthErrorCode {
    pub fn parse(value: &str) -> Option<Self> {
        let valid = value.len() <= 64
            && value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        valid.then(|| Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn validated<C>(decoder: &mut Decoder<'_>, _: &mut C) -> Result<String, decode::Error> {
    OAuthErrorCode::parse(decoder.str()?)
        .map(|code| code.0)
        .ok_or_else(|| decode::Error::message("invalid OAuth error code"))
}

// Discovery can take 30 seconds, plus registration. Token exchange and local edits have shorter bounds.
const DISCOVERY: Duration = Duration::from_secs(65);
const EXCHANGE: Duration = Duration::from_secs(35);
const LOCAL: Duration = Duration::from_secs(5);

#[rrpc::service]
pub trait McpOAuth {
    #[rpc(timeout = LOCAL, retry = safe)]
    fn clients(project: ProjectId) -> Query<Clients>;

    #[rpc(timeout = DISCOVERY, retry = safe)]
    fn inspect(target: Target) -> Query<Review>;

    #[rpc(timeout = DISCOVERY, retry = never)]
    fn begin(request: Begin) -> Command<Started>;

    #[rpc(timeout = EXCHANGE, retry = never)]
    fn finish(request: Finish) -> Command<Finished>;

    #[rpc(timeout = LOCAL, retry = never)]
    fn cancel(id: ToolSignInId) -> Command<()>;

    #[rpc(timeout = LOCAL, retry = never)]
    fn manage(request: Manage) -> Command<Clients>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[rrpc::message]
    #[derive(Debug, PartialEq, Eq)]
    enum Earlier {
        #[n(4)]
        Failed(#[n(1)] Problem),
    }

    #[test]
    fn only_short_oauth_identifiers_survive_the_wire() {
        let code = OAuthErrorCode::parse("unapproved_scope").unwrap();
        let bytes = rrpc::encode("unapproved_scope".to_owned()).unwrap();
        assert_eq!(rrpc::encode(code.clone()).unwrap(), bytes);
        assert_eq!(rrpc::decode::<OAuthErrorCode>(&bytes).unwrap(), code);
        assert!(OAuthErrorCode::parse(&"a".repeat(64)).is_some());
        for bad in [
            "",
            "_code",
            "aB",
            "a2",
            "a-b",
            "https://example.com",
            "one two",
            "x=secret",
            "error\ncode",
            &"a".repeat(65),
        ] {
            assert!(OAuthErrorCode::parse(bad).is_none(), "{bad:?}");
            assert!(rrpc::decode::<OAuthErrorCode>(&rrpc::encode(bad.to_owned()).unwrap()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn peers_without_an_error_identifier_still_read_the_recovery() {
        let old = Earlier::Failed(Problem::StartAgain);
        let new = Finished::Failed(Problem::StartAgain, Some(OAuthErrorCode::parse("invalid_scope").unwrap()));
        let read: Earlier = rrpc::decode(&rrpc::encode(new).unwrap()).unwrap();
        assert_eq!(read, old);
        let read: Finished = rrpc::decode(&rrpc::encode(old).unwrap()).unwrap();
        assert_eq!(read, Finished::Failed(Problem::StartAgain, None));
    }
}

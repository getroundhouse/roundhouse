use std::time::Duration;

use protocol::client::tool_sign_ins::NoToolSignIn;
use protocol::model::{ToolScopes, ToolServerUrl};
use tokio::time::{Instant, timeout_at};
use tool_server_http::Challenge;
use url::Url;

use super::asking::as_nobody;
use super::metadata::{AuthorizationServerMetadata, ServerMetadata};
use super::reading::{Read, authorization_server_metadata, server_metadata};
use super::{Found, Issuer, Takes, Way};
use crate::failure::host_of;
use crate::fetch::{Caller, url_of};
use crate::offline_access::lists_offline;
use crate::{Failure, ToolSignIn};

/// For several calls together, each answered in well under a second.
pub(super) const FIND_WITHIN: Duration = Duration::from_secs(30);

enum Said {
    Found(Found),
    Nothing,
    Unread(Failure),
}

impl ToolSignIn {
    /// A server that answers anyone may still take a sign-in, which only its metadata says, and has none where that's
    /// missing or can't be read.
    pub async fn find(&self, server: &ToolServerUrl) -> Result<Found, Failure> {
        match self.discover(server).await? {
            Found::SignIn(ref way) if let Takes::Manual(reason) = &way.takes => Ok(Found::NoWay(reason.clone())),
            found @ (Found::SignIn(_) | Found::NoSignIn | Found::NoWay(_)) => Ok(found),
        }
    }

    /// Also returns a verified way when the person must supply a registration.
    pub async fn discover(&self, server: &ToolServerUrl) -> Result<Found, Failure> {
        let by = Instant::now() + FIND_WITHIN;
        let url = url_of(server)?;
        let timed_out = || Failure::TimedOut { host: url.host_str().unwrap_or_default().to_string() };
        let asking = async {
            let calls = self.calls_for(&url).await?;
            let challenge = as_nobody(&calls, &url).await?;
            Ok((calls, challenge))
        };
        let (calls, asked) = timeout_at(by, asking).await.unwrap_or_else(|_| Err(timed_out()))?;
        let asks = asked.is_some();
        let looking = look(&calls, server, &url, asked.unwrap_or_default());
        match timeout_at(by, looking).await.unwrap_or_else(|_| Ok(Said::Unread(timed_out())))? {
            Said::Found(found) => Ok(found),
            Said::Nothing | Said::Unread(_) if !asks => Ok(Found::NoSignIn),
            Said::Nothing => Ok(Found::NoWay(NoToolSignIn::NoAuthorizationServer)),
            Said::Unread(failure) => Err(failure),
        }
    }
}

/// An `Err` is of what's there and can't be right.
async fn look(calls: &Caller<'_>, server: &ToolServerUrl, url: &Url, challenge: Challenge) -> Result<Said, Failure> {
    let metadata = match server_metadata(calls, url, &challenge).await? {
        Read::Right(metadata) => metadata,
        Read::OfAnother(said) => {
            let host = host_of(&said).unwrap_or_default();
            return Ok(Said::Found(Found::NoWay(NoToolSignIn::OtherServer { host })));
        }
        Read::Nothing => return Ok(Said::Nothing),
        Read::Unread(failure) => return Ok(Said::Unread(failure)),
    };
    // Which of several authorization servers is the client's choice, and the first is the one the server puts first.
    let Some(issuer) = metadata.authorization_servers.first() else { return Ok(Said::Nothing) };
    let issuer = super::way::discovery_issuer(url, issuer);
    match authorization_server_metadata(calls, issuer).await? {
        Read::Right(of_issuer) => Ok(Said::Found(way(calls, server, challenge, metadata, of_issuer)?)),
        Read::OfAnother(said) => {
            // An issuer that was fetched always has a host.
            let asked = host_of(issuer).unwrap_or_default();
            Err(Failure::OtherIssuer { asked, host: host_of(&said) })
        }
        Read::Nothing => Ok(Said::Nothing),
        Read::Unread(failure) => Ok(Said::Unread(failure)),
    }
}

fn way(
    calls: &Caller<'_>,
    server: &ToolServerUrl,
    challenge: Challenge,
    metadata: ServerMetadata,
    authorization_server: AuthorizationServerMetadata,
) -> Result<Found, Failure> {
    let issuer = Issuer::new(&authorization_server.issuer);
    let host = || host_of(issuer.as_str()).unwrap_or_default();
    let takes = match (&authorization_server.registration_endpoint, authorization_server.takes_client_documents()) {
        (_, true) => Takes::Documents,
        (None, false) => Takes::Manual(NoToolSignIn::OnlyRegisteredClients { host: host() }),
        (Some(_), false) if !authorization_server.takes_clients_without_secrets() => {
            Takes::Manual(NoToolSignIn::OnlyClientsWithSecrets { host: host() })
        }
        (Some(endpoint), false) => Takes::Registered { endpoint: calls.address(endpoint)? },
    };
    if !authorization_server.takes_s256() {
        return Ok(Found::NoWay(NoToolSignIn::NoS256 { host: host() }));
    }
    let says_iss = authorization_server.says_iss();
    let offered = ToolScopes::of(metadata.scopes_supported.unwrap_or_default());
    let scopes = challenge.scope.clone().unwrap_or_else(|| offered.clone());
    let offline = lists_offline(&authorization_server.scopes_supported.unwrap_or_default());
    Ok(Found::SignIn(Box::new(Way {
        server: server.clone(),
        resource: metadata.resource,
        issuer,
        authorization_endpoint: calls.address(&authorization_server.authorization_endpoint)?,
        token_endpoint: calls.address(&authorization_server.token_endpoint)?,
        takes,
        says_iss,
        offered,
        required: challenge.scope.unwrap_or_default(),
        methods: authorization_server.token_endpoint_auth_methods_supported,
        scopes,
        offline,
    })))
}

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use protocol::model::ToolScopes;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom as _, SystemRandom};

use super::RedirectUri;
use crate::offline_access::{has_offline, offline};
use crate::secrets::Verifier;
use crate::{AuthorizationPage, Client, Failure, Registration, SignInState, ToolSignIn, Way};

#[derive(Debug)]
pub struct Started {
    pub page: AuthorizationPage,
    /// Kept in memory until it finishes.
    pub pending: Pending,
}

/// Holds the issuer, checked, since MCP has a client record it before the person is sent anywhere.
#[derive(Debug)]
pub struct Pending {
    pub(super) way: Way,
    pub(super) client: Client,
    pub(super) redirect: RedirectUri,
    pub(super) scopes: ToolScopes,
    pub(super) state: SignInState,
    pub(super) verifier: Verifier,
}

impl Pending {
    pub fn registration(&self) -> Option<&Registration> {
        self.client.registration()
    }
}

impl ToolSignIn {
    /// `scopes` are those the way asks for and, signing in again, those granted before and wanted since. What asks
    /// for a refresh token is added where the authorization server has it. Sends nothing.
    pub fn begin(
        &self,
        way: Way,
        client: Client,
        scopes: ToolScopes,
        redirect: RedirectUri,
    ) -> Result<Started, Failure> {
        let scopes = if way.offline { offline(scopes) } else { scopes };
        self.begin_with_scopes(way, client, scopes, redirect)
    }

    /// Ask for exactly the scopes returned by [`Way::reviewed_scopes`].
    pub fn begin_with_scopes(
        &self,
        way: Way,
        client: Client,
        scopes: ToolScopes,
        redirect: RedirectUri,
    ) -> Result<Started, Failure> {
        if let Client::Supplied(supplied) = &client
            && (supplied.issuer != way.issuer
                || redirect.as_str() != protocol::client::mcp_oauth::registered_redirect())
        {
            return Err(Failure::WrongIssuer);
        }
        let (state, verifier) = (SignInState::new(random()?), Verifier::new(random()?));
        let mut page = way.authorization_endpoint.clone();
        {
            let mut asks = page.query_pairs_mut();
            asks.append_pair("response_type", "code")
                .append_pair("client_id", self.id_of(&client).as_str())
                .append_pair("redirect_uri", redirect.as_str())
                .append_pair("state", state.as_str())
                .append_pair("code_challenge", &challenge_of(&verifier))
                .append_pair("code_challenge_method", "S256")
                .append_pair("resource", &way.resource);
            if !scopes.is_empty() {
                asks.append_pair("scope", &scopes.to_string());
            }
            // OIDC gives a refresh token only to someone asked to consent, by Core 1.0, section 11.
            if way.issuer.is_google() {
                asks.append_pair("access_type", "offline").append_pair("prompt", "consent");
            } else if has_offline(&scopes) {
                asks.append_pair("prompt", "consent");
            }
        }
        let page = AuthorizationPage::new(page);
        Ok(Started { page, pending: Pending { way, client, redirect, scopes, state, verifier } })
    }
}

pub(crate) fn challenge_of(verifier: &Verifier) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_str().as_bytes()))
}

/// 256 bits, in 43 characters a URL takes, as RFC 7636, section 4.1, has a verifier.
pub(crate) fn random() -> Result<String, Failure> {
    let mut bytes = [0_u8; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Failure::NoRandomness)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

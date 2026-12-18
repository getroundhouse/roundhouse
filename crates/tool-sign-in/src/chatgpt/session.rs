use serde::{Deserialize, Serialize};
use url::Url;

use super::authorization::{ISSUER, RESOURCE};
use super::identity::Keys;
use super::{Pending, Registration};
use crate::fetch::{Answer, json};
use crate::token_endpoint::Refusal;
use crate::{AccessToken, Failure, RefreshToken, Returned, ToolSignIn};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    SignIn(#[from] Failure),
    #[error("ChatGPT returned an incomplete sign-in")]
    InvalidResponse,
    #[error("couldn't verify the identity ChatGPT returned")]
    Identity,
    #[error("sign in to the same ChatGPT account and workspace")]
    DifferentAccount,
    #[error("ChatGPT didn’t grant access to your plan. Try again and allow plan use.")]
    NoPermission(Registration),
    #[error("ChatGPT needs you to sign in again")]
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub registration: Registration,
    pub access: AccessToken,
    pub expires_at_ms: i64,
    refresh: RefreshToken,
    scopes: String,
    pub(super) hint: IdToken,
}

protocol::tokens!(IdToken);

#[derive(Deserialize)]
struct Tokens {
    token_type: Option<String>,
    access_token: Option<AccessToken>,
    expires_in: Option<i64>,
    refresh_token: Option<RefreshToken>,
    scope: Option<String>,
    id_token: Option<IdToken>,
}

impl Tokens {
    fn session(
        self,
        registration: Registration,
        hint: IdToken,
        previous_scopes: Option<&str>,
        now_ms: i64,
    ) -> Result<Session, Error> {
        // Only a verified identity can be kept for another attempt. RFC 6749 lets a renewal omit unchanged scopes.
        let scopes = self.scope.or_else(|| previous_scopes.map(str::to_owned)).unwrap_or_default();
        if !scopes.split_ascii_whitespace().any(|s| s == "chatgpt.tokens.use.direct") {
            return Err(Error::NoPermission(registration));
        }
        let access = self.access_token.ok_or(Error::InvalidResponse)?;
        let refresh = self.refresh_token.ok_or(Error::InvalidResponse)?;
        let expires = self.expires_in.filter(|&s| s > 0).ok_or(Error::InvalidResponse)?;
        let expires_at_ms = expires.checked_mul(1000).and_then(|ms| now_ms.checked_add(ms));
        if !self.token_type.is_some_and(|kind| kind.eq_ignore_ascii_case("Bearer"))
            || access.as_str().is_empty()
            || !access.as_str().bytes().all(|b| b.is_ascii_graphic())
            || refresh.as_str().trim().is_empty()
        {
            return Err(Error::InvalidResponse);
        }
        Ok(Session {
            registration,
            access,
            refresh,
            hint,
            scopes,
            expires_at_ms: expires_at_ms.ok_or(Error::InvalidResponse)?,
        })
    }
}

/// These endpoints come from the issuer's `OpenID` configuration. There is no discovery through an address supplied
/// by a workspace, a client or a callback.
pub(super) struct Issuer<'a> {
    pub(super) origin: Url,
    pub(super) http: &'a ToolSignIn,
}

impl<'a> Issuer<'a> {
    fn openai(http: &'a ToolSignIn) -> Result<Self, Error> {
        Ok(Self { origin: Url::parse(ISSUER).map_err(|_| Error::InvalidResponse)?, http })
    }

    async fn post(&self, path: &str, form: &[(&str, &str)]) -> Result<Answer, Error> {
        let calls = self.http.calls_for(&self.origin).await?;
        let mut url = self.origin.clone();
        url.set_path(path);
        Ok(calls.post_form(&url, form).await?)
    }

    async fn exchange(&self, form: &[(&str, &str)], renewing: bool) -> Result<Tokens, Error> {
        let answer = self.post("/api/accounts/oauth/token", form).await?;
        if let Some(Refusal { error }) = json(&answer).filter(|_| answer.refused()) {
            if renewing
                && matches!(
                    error.code(),
                    Some(
                        "invalid_grant"
                            | "invalid_refresh_token"
                            | "token_expired"
                            | "refresh_token_expired"
                            | "refresh_token_invalidated"
                            | "refresh_token_reused"
                    )
                )
            {
                return Err(Error::Expired);
            }
            return Err(Failure::NoTokens(error).into());
        }
        if !answer.succeeded() {
            return Err(answer.failure().into());
        }
        json(&answer).ok_or(Error::InvalidResponse)
    }

    pub(super) async fn finish(&self, pending: Pending, returned: Returned, now_ms: i64) -> Result<Session, Error> {
        let (client, code) = pending.checked(returned)?;
        let tokens = self
            .exchange(
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", client.as_str()),
                    ("code", code.as_str()),
                    ("code_verifier", pending.verifier.as_str()),
                    ("redirect_uri", pending.redirect.as_str()),
                    ("resource", RESOURCE),
                ],
                false,
            )
            .await?;
        let id = tokens.id_token.clone().ok_or(Error::Identity)?;
        let mut url = self.origin.clone();
        url.set_path("/.well-known/jwks.json");
        let answer = self.http.calls_for(&url).await?.get_direct(&url).await?;
        if !answer.succeeded() {
            return Err(answer.failure().into());
        }
        let keys: Keys = json(&answer).ok_or(Error::Identity)?;
        let registration = keys.identify(id.as_str(), client, &pending.nonce, now_ms).ok_or(Error::Identity)?;
        if pending.returning.is_some_and(|r| !r.same_account(&registration)) {
            return Err(Error::DifferentAccount);
        }
        tokens.session(registration, id, None, now_ms)
    }

    pub(super) async fn renew(&self, session: &Session, now_ms: i64) -> Result<Session, Error> {
        let tokens = self
            .exchange(
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", session.registration.client.as_str()),
                    ("refresh_token", session.refresh.as_str()),
                    ("resource", RESOURCE),
                ],
                true,
            )
            .await?;
        // Only the ID token verified against the original nonce can identify the returning account.
        tokens.session(session.registration.clone(), session.hint.clone(), Some(&session.scopes), now_ms)
    }

    pub(super) async fn revoke(&self, session: &Session) -> Result<(), Error> {
        let answer = self
            .post(
                "/api/accounts/oauth/revoke",
                &[
                    ("token", session.refresh.as_str()),
                    ("token_type_hint", "refresh_token"),
                    ("client_id", session.registration.client.as_str()),
                ],
            )
            .await?;
        if answer.succeeded() { Ok(()) } else { Err(answer.failure().into()) }
    }
}

impl Pending {
    pub async fn finish(self, http: &ToolSignIn, returned: Returned, now_ms: i64) -> Result<Session, Error> {
        Issuer::openai(http)?.finish(self, returned, now_ms).await
    }
}

impl Session {
    /// Serialize calls on this registration and save the replacement before handing out its access token.
    pub async fn renew(&self, http: &ToolSignIn, now_ms: i64) -> Result<Self, Error> {
        Issuer::openai(http)?.renew(self, now_ms).await
    }

    pub async fn revoke(&self, http: &ToolSignIn) -> Result<(), Error> {
        Issuer::openai(http)?.revoke(self).await
    }
}

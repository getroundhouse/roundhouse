use protocol::client::mcp_oauth::ClientSecret;
use protocol::model::{ToolScopes, ToolServerUrl};
use serde::{Deserialize, Serialize};

use crate::fetch::url_of;
use crate::supplied::Method;
use crate::token_endpoint::{Refusal, granted, refused};
use crate::{ClientId, Failure, Granted, Issuer, OauthError, RefreshToken, ToolSignIn};

const INVALID_GRANT: &str = "invalid_grant";

/// What renews a sign-in besides its refresh token. It has no secret in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renewable {
    pub(crate) server: ToolServerUrl,
    pub(crate) resource: String,
    pub(crate) issuer: Issuer,
    pub(crate) token_endpoint: String,
    pub(crate) client_id: ClientId,
    #[serde(default, skip_serializing_if = "Method::is_public")]
    pub(crate) method: Method,
    pub(crate) scopes: ToolScopes,
}

#[derive(Debug)]
pub enum Renewal {
    /// Keep these before anything relies on them, since the refresh token may be a new one, with the last refused from
    /// then on.
    Renewed(Granted),
    /// Refused for good: the refresh token is no good, or the authorization server no longer knows a client it
    /// registered.
    SignInAgain(OauthError),
}

impl Renewable {
    #[cfg(any(test, feature = "testing"))]
    pub fn seeded(server: ToolServerUrl) -> Self {
        let resource = server.as_str().to_string();
        Self {
            server,
            resource,
            issuer: Issuer::new("https://seeded.invalid"),
            token_endpoint: "https://seeded.invalid/token".to_string(),
            client_id: ClientId::of_document("seeded"),
            method: Method::Public,
            scopes: ToolScopes::default(),
        }
    }

    pub fn issuer(&self) -> &Issuer {
        &self.issuer
    }

    pub fn client_id(&self) -> &ClientId {
        &self.client_id
    }

    pub fn scopes(&self) -> &ToolScopes {
        &self.scopes
    }
}

impl ToolSignIn {
    /// Only one call at a time may be given a refresh token. A failure may pass, and is no reason to sign in again.
    /// *Unconfirmed:* trying again after every answer but tokens, `invalid_grant`, and `invalid_client` of a registered
    /// client.
    ///
    /// `invalid_client` for the client document is a [`Failure::NoTokens`], since an authorization server says it
    /// whenever it can't fetch the document, and a document briefly missing would otherwise end every sign-in made
    /// with it.
    pub async fn renew(&self, renewable: &Renewable, refresh: &RefreshToken) -> Result<Renewal, Failure> {
        self.renew_with(renewable, refresh, None).await
    }

    /// Resolve the current secret at renewal time. Rotating one doesn't change the grant.
    pub async fn renew_with(
        &self,
        renewable: &Renewable,
        refresh: &RefreshToken,
        secret: Option<&ClientSecret>,
    ) -> Result<Renewal, Failure> {
        let form =
            [("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("resource", &renewable.resource)];
        let calls = self.calls_for(&url_of(&renewable.server)?).await?;
        let endpoint = calls.address(&renewable.token_endpoint)?;
        let answer = renewable.method.exchange(&calls, &endpoint, &renewable.client_id, secret, &form).await?;
        if let Some(Refusal { error }) = refused(&answer) {
            let of_document = renewable.client_id == self.document;
            if matches!(error.code(), Some(INVALID_GRANT | "invalid_refresh_token"))
                || (error.is_invalid_client() && !of_document && secret.is_none())
            {
                return Ok(Renewal::SignInAgain(error));
            }
            if error.is_invalid_client() {
                return Err(Failure::NoTokens(error));
            }
        }
        let mut granted = granted(answer)?;
        // One that isn't replaced is still good, by RFC 6749, section 6.
        granted.refresh.get_or_insert_with(|| refresh.clone());
        Ok(Renewal::Renewed(granted))
    }
}

use serde::{Deserialize, Serialize};
use url::Url;

use super::session::{Error, IdToken, Session};
use crate::secrets::Verifier;
use crate::signing_in::{challenge_of, random};
use crate::{AuthorizationCode, AuthorizationPage, ClientId, RedirectUri, Returned, SignInState};

pub(super) const ISSUER: &str = "https://auth.openai.com";
pub(super) const RESOURCE: &str = "https://api.openai.com/v1";
const DYNAMIC: &str = "dynamic_agent_client";
const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    pub(super) client: ClientId,
    pub(super) subject: String,
    pub email: String,
}

impl Registration {
    pub fn same_account(&self, other: &Self) -> bool {
        self.client == other.client && self.subject == other.subject
    }

    /// Only after the person asks again for a plan they didn't grant on the previous attempt.
    pub fn request_plan(&self, host: &str, redirect: RedirectUri) -> Result<(Pending, AuthorizationPage), Error> {
        Pending::start(host, redirect, Some(self.clone()), Prompt::Consent)
    }
}

#[derive(Clone, Copy)]
enum Prompt<'a> {
    Usual,
    Consent,
    WithHint(&'a IdToken),
}

#[derive(Debug)]
pub struct Pending {
    pub(super) returning: Option<Registration>,
    pub(super) redirect: RedirectUri,
    pub(super) verifier: Verifier,
    pub(super) nonce: SignInState,
    state: SignInState,
}

impl Session {
    /// A sign-in to renew an existing login can skip the account picker. Disconnecting keeps only the registration.
    pub fn sign_in_again(&self, host: &str, redirect: RedirectUri) -> Result<(Pending, AuthorizationPage), Error> {
        Pending::start(host, redirect, Some(self.registration.clone()), Prompt::WithHint(&self.hint))
    }
}

impl Pending {
    /// The host ID belongs to the installation. Each attempt gets a fresh verifier, state and nonce.
    pub fn begin(
        host: &str,
        redirect: RedirectUri,
        returning: Option<Registration>,
    ) -> Result<(Self, AuthorizationPage), Error> {
        Self::start(host, redirect, returning, Prompt::Usual)
    }

    fn start(
        host: &str,
        redirect: RedirectUri,
        returning: Option<Registration>,
        prompt: Prompt<'_>,
    ) -> Result<(Self, AuthorizationPage), Error> {
        let pending = Self {
            returning,
            redirect,
            verifier: Verifier::new(random()?),
            nonce: SignInState::new(random()?),
            state: SignInState::new(random()?),
        };
        let mut page = Url::parse(ISSUER).map_err(|_| Error::InvalidResponse)?;
        page.set_path("/api/accounts/authorize");
        {
            let mut query = page.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", pending.redirect.as_str())
                .append_pair("ext_agent_host_id", host)
                .append_pair("state", pending.state.as_str())
                .append_pair("nonce", pending.nonce.as_str())
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge_of(&pending.verifier))
                .append_pair("resource", RESOURCE)
                .append_pair("scope", SCOPES);
            if let Some(saved) = &pending.returning {
                query.append_pair("client_id", saved.client.as_str()).append_pair("login_hint", &saved.email);
                match prompt {
                    Prompt::Usual => {}
                    Prompt::Consent => {
                        query.append_pair("prompt", "consent");
                    }
                    Prompt::WithHint(id) => {
                        query.append_pair("id_token_hint", id.as_str());
                    }
                }
            } else {
                query.append_pair("client_id", DYNAMIC).append_pair("agent_name_hint", "Roundhouse");
            }
        }
        Ok((pending, AuthorizationPage::new(page)))
    }

    /// A callback for a different attempt must leave the right one open.
    pub fn accepts(&self, returned: &Returned) -> bool {
        returned.belongs_to(&self.state)
    }

    pub(super) fn checked(&self, returned: Returned) -> Result<(ClientId, AuthorizationCode), Error> {
        let (code, issued) = returned.checked(&self.state, ISSUER, false)?;
        let issued = issued.as_deref();
        let client = if let Some(saved) = &self.returning {
            if issued.is_some_and(|id| id != saved.client.as_str()) {
                return Err(Error::DifferentAccount);
            }
            saved.client.clone()
        } else {
            issued.filter(|&id| id != DYNAMIC).and_then(ClientId::given).ok_or(Error::InvalidResponse)?
        };
        let code = code.filter(|code| !code.as_str().is_empty()).ok_or(Error::InvalidResponse)?;
        Ok((client, code))
    }
}

use super::{Pending, Returned};
use crate::fetch::url_of;
use crate::token_endpoint::{Refusal, granted, refused};
use crate::{AuthorizationCode, Failure, Granted, Registration, Renewable, ToolSignIn};

#[derive(Debug)]
pub struct SignedIn {
    pub renewable: Renewable,
    pub granted: Granted,
    pub registration: Option<Registration>,
}

impl ToolSignIn {
    /// [`Failure::WrongState`] leaves this sign-in waiting. Any other failure ends it, since a code is good once.
    pub async fn finish(&self, pending: &Pending, returned: Returned) -> Result<SignedIn, Failure> {
        let code = pending.code(returned)?;
        let Pending { way, client, redirect, scopes, verifier, .. } = pending;
        let client_id = self.id_of(client);
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", verifier.as_str()),
            ("resource", &way.resource),
        ];
        let calls = self.calls_for(&url_of(&way.server)?).await?;
        let (method, secret) = client.authentication();
        let answer = method.exchange(&calls, &way.token_endpoint, client_id, secret, &form).await?;
        if let Some(Refusal { error }) = refused(&answer) {
            return Err(Failure::NoTokens(error));
        }
        let renewable = Renewable {
            server: way.server.clone(),
            resource: way.resource.clone(),
            issuer: way.issuer.clone(),
            token_endpoint: way.token_endpoint.clone().into(),
            client_id: client_id.clone(),
            method,
            scopes: scopes.clone(),
        };
        Ok(SignedIn { renewable, granted: granted(answer)?, registration: client.registration().cloned() })
    }
}

impl Failure {
    /// Whether, in this failure of [`ToolSignIn::finish`], the person was sent back with this sign-in's state, from the
    /// authorization server that was asked, which its page does only for a client it knows.
    pub fn was_sent_back(&self) -> bool {
        match self {
            Failure::WrongState | Failure::WrongIssuer => false,
            Failure::Unanswered { .. }
            | Failure::TimedOut { .. }
            | Failure::Busy { .. }
            | Failure::Answered { .. }
            | Failure::Unreadable { .. }
            | Failure::NotFetched { .. }
            | Failure::OtherIssuer { .. }
            | Failure::RefusedByPerson
            | Failure::RefusedAtPage(_)
            | Failure::NoTokens(_)
            | Failure::NoRandomness => true,
        }
    }
}

impl Pending {
    /// Nothing in `returned` is believed, not even a refusal, until its state and issuer are checked, as MCP has a
    /// client do.
    fn code(&self, returned: Returned) -> Result<AuthorizationCode, Failure> {
        let (code, _) = returned.checked(&self.state, self.way.issuer.as_str(), self.way.says_iss)?;
        code.ok_or_else(|| {
            let host = self.way.authorization_endpoint.host_str().unwrap_or_default().to_string();
            Failure::Unreadable { host, what: "neither a code nor an error" }
        })
    }
}

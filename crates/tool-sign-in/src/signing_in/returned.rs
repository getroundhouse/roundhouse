use url::form_urlencoded;

use crate::{AuthorizationCode, Failure, OauthError, SignInState};

/// What the person was sent back with, unchecked.
#[derive(Debug, Default)]
pub struct Returned {
    code: Option<AuthorizationCode>,
    state: Option<SignInState>,
    client_id: Option<String>,
    iss: Option<String>,
    error: Option<OauthError>,
    /// Whether a parameter was there twice, which RFC 6749, section 3.1, has no server send.
    repeated: bool,
}

impl Returned {
    pub fn of_query(query: &str) -> Self {
        let mut returned = Returned::default();
        for (name, value) in form_urlencoded::parse(query.as_bytes()) {
            let repeated = match &*name {
                "code" => returned.code.replace(AuthorizationCode::new(value)).is_some(),
                "state" => returned.state.replace(SignInState::new(value)).is_some(),
                "client_id" => returned.client_id.replace(value.into_owned()).is_some(),
                "iss" => returned.iss.replace(value.into_owned()).is_some(),
                "error" => returned.error.replace(OauthError::new(&value)).is_some(),
                _ => false,
            };
            returned.repeated |= repeated;
        }
        returned
    }

    pub(crate) fn belongs_to(&self, state: &SignInState) -> bool {
        !self.repeated && self.state.as_ref() == Some(state)
    }

    /// Check the callback before acting on anything it contains, even an error. RFC 9207, section 2.4, requires the
    /// exact issuer whenever present, and an issuer if the authorization server said it would send one.
    pub(crate) fn checked(
        self,
        state: &SignInState,
        issuer: &str,
        requires_issuer: bool,
    ) -> Result<(Option<AuthorizationCode>, Option<String>), Failure> {
        if !self.belongs_to(state) {
            return Err(Failure::WrongState);
        }
        if self.iss.as_deref().map_or(requires_issuer, |iss| iss != issuer) {
            return Err(Failure::WrongIssuer);
        }
        match self.error {
            Some(error) if error.code() == Some("access_denied") => Err(Failure::RefusedByPerson),
            Some(error) => Err(Failure::RefusedAtPage(error)),
            None => Ok((self.code, self.client_id)),
        }
    }
}

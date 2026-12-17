use protocol::model::{ToolScopes, ToolSignInId, ToolSignInStatus};
use protocol::worker::TokenNumber;
use serde::{Deserialize, Serialize};
use tool_sign_in::{AccessToken, Granted, RefreshToken, Registration, Renewable, SignedIn};

use crate::store::later_ms;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptSignIn {
    /// Finishing it again is answered by it.
    pub(super) made_by: ToolSignInId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) device: Option<protocol::model::DeviceId>,
    pub(super) renewable: Renewable,
    /// `None` where it was made with the client document, and once its authorization server has said it knows no such
    /// client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) registration: Option<Registration>,
    pub(super) number: TokenNumber,
    /// `None` once it's gone, after which only the person signing in again brings it back, with what it was asked to
    /// allow.
    pub(super) tokens: Option<KeptTokens>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) cant_renew: bool,
    /// Empty where it hasn't said, which means what it was asked for, and in a file from a build that didn't keep it.
    #[serde(default, skip_serializing_if = "ToolScopes::is_empty")]
    pub(super) granted: ToolScopes,
    /// What its server refused a call for the lack of, for signing in again to ask for.
    #[serde(default, skip_serializing_if = "ToolScopes::is_empty")]
    pub(super) wants: ToolScopes,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(super) struct KeptTokens {
    pub(super) access: AccessToken,
    /// By the hub's clock, or `None` where its authorization server didn't say, so it's used until it's refused.
    pub(super) ends_at_ms: Option<i64>,
    /// `None` where nothing renews it.
    pub(super) refresh: Option<RefreshToken>,
}

impl KeptSignIn {
    #[cfg(any(test, feature = "testing"))]
    pub(super) fn seeded(url: protocol::model::ToolServerUrl, status: ToolSignInStatus) -> Self {
        let tokens = match status {
            ToolSignInStatus::Works | ToolSignInStatus::CantRenew | ToolSignInStatus::NeedsMoreAccess => {
                Some(KeptTokens { access: AccessToken::new("seeded-access-token"), ends_at_ms: None, refresh: None })
            }
            ToolSignInStatus::NeedsSignIn | ToolSignInStatus::Unknown => None,
        };
        let wants = match status {
            ToolSignInStatus::NeedsMoreAccess => ToolScopes::of(["seeded:more"]),
            ToolSignInStatus::Works
            | ToolSignInStatus::CantRenew
            | ToolSignInStatus::NeedsSignIn
            | ToolSignInStatus::Unknown => ToolScopes::default(),
        };
        Self {
            made_by: ToolSignInId::from("seeded"),
            device: None,
            cant_renew: status == ToolSignInStatus::CantRenew,
            renewable: Renewable::seeded(url),
            registration: None,
            number: TokenNumber::FIRST,
            tokens,
            granted: ToolScopes::default(),
            wants,
        }
    }

    pub(super) fn next_number(before: Option<&KeptSignIn>) -> TokenNumber {
        before.map_or(TokenNumber::FIRST, |before| before.number.next())
    }

    pub(super) fn new(
        made_by: ToolSignInId,
        device: Option<protocol::model::DeviceId>,
        signed_in: SignedIn,
        given_at_ms: i64,
        number: TokenNumber,
        before: Option<&KeptSignIn>,
    ) -> Self {
        let SignedIn { renewable, granted, registration } = signed_in;
        // What was wanted at another authorization server is nothing to this one.
        let before = before.filter(|before| before.renewable.issuer() == renewable.issuer());
        let (tokens, granted) = KeptTokens::given(granted, given_at_ms);
        let granted = granted.unwrap_or_default();
        // What was wanted after this one was asked for is still to ask for, unless it was granted all the same.
        let wants = before.map_or_default(|before| before.wants.clone().without(renewable.scopes()).without(&granted));
        Self {
            made_by,
            device,
            cant_renew: false,
            renewable,
            registration,
            number,
            tokens: Some(tokens),
            granted,
            wants,
        }
    }

    /// Beyond what its server says then, so nothing that worked stops working. What was granted may be more than was
    /// asked for, and less where the person left some out, which is still asked for.
    pub(super) fn to_ask_for(&self) -> ToolScopes {
        self.renewable.scopes().clone().and(&self.granted).and(&self.wants)
    }

    /// What was granted without being asked for doesn't count, since asking for that by name may change something.
    pub(super) fn wants_in_vain(&self, wants: &ToolScopes) -> bool {
        self.renewable.scopes().has_all(wants)
    }

    /// One that doesn't say what it granted granted the same.
    pub(super) fn renewed(self, granted: Granted, given_at_ms: i64) -> Self {
        let (tokens, granted) = KeptTokens::given(granted, given_at_ms);
        let granted = granted.unwrap_or(self.granted);
        Self { cant_renew: false, number: self.number.next(), tokens: Some(tokens), granted, ..self }
    }

    pub(super) fn gone(self) -> Self {
        Self { tokens: None, cant_renew: false, ..self }
    }

    pub(super) fn unregistered(self) -> Self {
        Self { registration: None, ..self }
    }

    pub(super) fn status(&self) -> ToolSignInStatus {
        match self.tokens {
            Some(_) if self.cant_renew => ToolSignInStatus::CantRenew,
            Some(_) if self.wants.is_empty() => ToolSignInStatus::Works,
            Some(_) => ToolSignInStatus::NeedsMoreAccess,
            None => ToolSignInStatus::NeedsSignIn,
        }
    }
}

impl KeptTokens {
    /// The tokens don't keep what it says they're allowed, since that outlasts them.
    fn given(granted: Granted, given_at_ms: i64) -> (Self, Option<ToolScopes>) {
        let Granted { access, lasts, refresh, scopes } = granted;
        (Self { access, ends_at_ms: lasts.map(|lasts| later_ms(given_at_ms, lasts)), refresh }, scopes)
    }
}

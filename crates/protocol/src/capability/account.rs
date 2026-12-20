use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::LoginDescription;

area! { "the account";
    /// Who the agent runs as, from a one-off call that starts no conversation. The account's ID is the same in every
    /// build.
    Account => 1 account: Claimed,
    /// How much of each of the account's limits is used, when the agent hears, or else when the adapter asks, at most
    /// every five minutes while the agent works.
    Limits => 2 limits: Claimed,
    /// What the account can spend past its limits, and whether the agent goes on into it. The hub drops the report.
    Credits => 3 credits: Claimed,
    /// The hub can hold a login for the account and hand it to the agent, so its machine needs no login.
    HeldLogin => 4 held_login: LoginDescription,
    /// The agent runs models from several providers, each signed in to apart, and each model says whose it is.
    ModelProviders => 5 model_providers: Claimed,
    /// Every credential helper request on this run, including cache hits. Report a gap if any observation is lost.
    CredentialRequests => 6 credential_requests: CredentialRequests,
    /// Each request has a matching delivery outcome, including failures and unconfirmed writes.
    /// Requires credential requests. Supplying a credential alone doesn't confirm delivery.
    CredentialDelivery => 7 credential_delivery: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CredentialRequests {
    /// The interval configured for this run, when the agent periodically asks for fresh access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub refresh_interval_ms: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Credits {
    pub state: CreditState,
    /// Of a monthly allowance, where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<u8>,
    /// As the agent words it, such as "$12.40", since accounts count in different units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CreditState {
    Off,
    /// The agent goes on into them once a limit is reached.
    On,
    InUse,
    Unlimited,
    #[serde(other)]
    Unknown,
}

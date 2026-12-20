use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::{LimitWindow, LoginDescription, ModelLabel, UsageLimit};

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

/// Its window isn't one of a fixed set, since each agent counts over its own windows, such as Codex's in minutes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// `None` where the agent doesn't say.
    pub window_minutes: Option<u32>,
    /// `None` for every model the account runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelLabel>,
    pub used_percent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<i64>,
    /// What the agent calls it, such as `seven_day_opus`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

const FIVE_HOURS: u32 = 5 * 60;
const A_WEEK: u32 = 7 * 24 * 60;

impl Limit {
    pub fn of(limit: &UsageLimit) -> Self {
        let window_minutes = match limit.window {
            LimitWindow::FiveHours => Some(FIVE_HOURS),
            LimitWindow::SevenDays | LimitWindow::ModelSevenDays => Some(A_WEEK),
            LimitWindow::Unknown => None,
        };
        Limit {
            window_minutes,
            model: limit.model.clone(),
            used_percent: limit.used_percent,
            resets_at_ms: limit.resets_at_ms,
            name: None,
        }
    }

    /// A window the account's record has no name for is `Unknown`.
    pub fn usage(&self) -> UsageLimit {
        let window = match (self.window_minutes, &self.model) {
            (Some(FIVE_HOURS), None) => LimitWindow::FiveHours,
            (Some(A_WEEK), None) => LimitWindow::SevenDays,
            (Some(A_WEEK), Some(_)) => LimitWindow::ModelSevenDays,
            _ => LimitWindow::Unknown,
        };
        let model = self.model.clone().filter(|_| window == LimitWindow::ModelSevenDays);
        UsageLimit {
            window,
            model,
            used_percent: self.used_percent,
            resets_at_ms: self.resets_at_ms,
            heard_at_ms: None,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_keeps_its_window_on_its_way_to_the_accounts_record() {
        let limit = |window, model: Option<&str>| UsageLimit {
            window,
            model: model.map(ModelLabel::new),
            used_percent: 40,
            resets_at_ms: Some(9),
            heard_at_ms: None,
        };
        for kept in [
            limit(LimitWindow::FiveHours, None),
            limit(LimitWindow::SevenDays, None),
            limit(LimitWindow::ModelSevenDays, Some("Fable")),
            limit(LimitWindow::Unknown, None),
        ] {
            assert_eq!(Limit::of(&kept).usage(), kept, "{:?}", kept.window);
        }

        let a_day = Limit { window_minutes: Some(24 * 60), ..Limit::of(&limit(LimitWindow::FiveHours, None)) };
        assert_eq!(a_day.usage().window, LimitWindow::Unknown);
    }
}

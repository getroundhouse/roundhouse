use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::limits::{self, A_WEEK, Amount, AtZero, Covers, FIVE_HOURS};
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

    /// As the hub keeps it. `None` for a window the hub has no name for, and for a model's limit that doesn't say
    /// whose it is, neither of which could be told from another. A model's week has only its label, which no chat
    /// can be matched to, so it's kept as covering something else.
    // Goes at worker protocol 8 with the JSON frame. A worker on 6 says its limits in this form.
    pub fn kept(&self) -> Option<limits::Limit> {
        let (id, label, covers) = match (self.window_minutes, &self.model) {
            (Some(FIVE_HOURS), None) => ("five_hours".to_string(), None, Covers::Account),
            (Some(A_WEEK), None) => ("seven_days".to_string(), None, Covers::Account),
            (Some(A_WEEK), Some(model)) => {
                let model = Some(model.as_str().trim()).filter(|model| !model.is_empty())?;
                (format!("seven_days/{model}"), Some(model.to_string()), Covers::Other)
            }
            _ => return None,
        };
        Some(limits::Limit {
            id: id.into(),
            label,
            group: None,
            amount: Amount::Share { used_percent: self.used_percent },
            window_minutes: self.window_minutes,
            resets_at_ms: self.resets_at_ms,
            covers,
            at_zero: AtZero::Stops,
            heard_at_ms: None,
        })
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
    fn a_limit_a_worker_says_is_kept_by_its_window_and_a_models_week_by_its_label() {
        let said = |window, model: Option<&str>| {
            Limit::of(&UsageLimit {
                window,
                model: model.map(ModelLabel::new),
                used_percent: 40,
                resets_at_ms: Some(9),
                heard_at_ms: None,
            })
        };
        let kept = |limit: Limit| limit.kept().map(|kept| (kept.id.to_string(), kept.label, kept.covers));

        assert_eq!(kept(said(LimitWindow::FiveHours, None)), Some(("five_hours".into(), None, Covers::Account)));
        assert_eq!(kept(said(LimitWindow::SevenDays, None)), Some(("seven_days".into(), None, Covers::Account)));
        assert_eq!(
            kept(said(LimitWindow::ModelSevenDays, Some(" Fable "))),
            Some(("seven_days/Fable".into(), Some("Fable".into()), Covers::Other))
        );
        let week = said(LimitWindow::SevenDays, None).kept().unwrap();
        assert_eq!((week.left_percent(), week.window_minutes, week.resets_at_ms), (Some(60), Some(A_WEEK), Some(9)));
        assert_eq!((week.at_zero, week.heard_at_ms), (AtZero::Stops, None));
    }

    #[test]
    fn a_limit_that_couldnt_be_told_from_another_isnt_kept() {
        let week = Limit::of(&UsageLimit {
            window: LimitWindow::SevenDays,
            model: None,
            used_percent: 40,
            resets_at_ms: None,
            heard_at_ms: None,
        });
        let of = |model: &str| Some(ModelLabel::new(model));

        assert_eq!(Limit { window_minutes: Some(24 * 60), ..week.clone() }.kept(), None, "a day");
        assert_eq!(Limit { window_minutes: None, ..week.clone() }.kept(), None, "no window said");
        assert_eq!(Limit { model: of("  "), ..week.clone() }.kept(), None, "a model's week that doesn't say whose");
        assert_eq!(Limit { window_minutes: Some(FIVE_HOURS), model: of("Fable"), ..week }.kept(), None);
    }
}

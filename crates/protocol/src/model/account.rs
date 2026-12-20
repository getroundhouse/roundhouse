use std::fmt;

use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, Rev};

/// The account an agent's CLI is logged in to on its worker's machine. Every part is `None` when the agent doesn't
/// say. A part added from `model_provider` on is added to [`AccountIdentity`](super::AccountIdentity) too.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentAccount {
    /// Agents under the same account share its limits. `None` when nobody is logged in, or the agent can't tell one
    /// login from another.
    #[serde(default)]
    pub id: Option<AccountId>,
    #[serde(default)]
    pub logged_in: bool,
    /// Who serves the model, such as `Anthropic API`, rather than a provider of workers.
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub login: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

impl AgentAccount {
    pub fn logged_in_as(&self) -> Option<&AccountId> {
        self.id.as_ref().filter(|_| self.logged_in)
    }
}

/// Who it is and what's left of its limits are the observations `AccountIdentity` and `AccountLimits`. The hub keeps a
/// record for each login it was given, which stays once the login is disconnected.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    /// What the person called it as they connected a login, since a token doesn't say whose it is.
    #[serde(default)]
    pub name: Option<String>,
    /// Set only where the hub chose the account's ID for a login it holds, or held, rather than an adapter.
    #[serde(default)]
    pub login_agent: Option<AgentKind>,
    /// `None` for an account agents run under through their worker's machine's login, and once disconnected.
    #[serde(default)]
    pub held_login: Option<HeldLogin>,
    /// When the person last sent something in a session that names the account, by the hub's clock. `None` until they
    /// have, and for an account last used before the hub kept this.
    #[serde(default)]
    pub used_at_ms: Option<i64>,
    /// `None` keeps none back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserve: Option<Reserve>,
    pub rev: Rev,
}

/// How much of an account's [`LimitWindow::SevenDays`] limit the person keeps for themselves, from 1 to 100 percent.
/// Automatic puts no new chat on the account once no more than this is left. The provider knows nothing of it, so
/// chats already on the account, and use outside Roundhouse, can still spend it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u8", into = "u8")]
pub struct Reserve(u8);

impl Reserve {
    pub const ALL: Reserve = Reserve(100);

    pub const fn new(percent: u8) -> Option<Reserve> {
        if percent >= 1 && percent <= 100 { Some(Reserve(percent)) } else { None }
    }

    pub fn percent(self) -> u8 {
        self.0
    }

    /// The one rule for it, which the hub places chats by and every client warns by, so they agree.
    pub fn reached_at(self, left_percent: u8) -> bool {
        left_percent <= self.0
    }
}

impl TryFrom<u8> for Reserve {
    type Error = ReserveOutOfRange;

    fn try_from(percent: u8) -> Result<Self, Self::Error> {
        Reserve::new(percent).ok_or(ReserveOutOfRange(percent))
    }
}

impl From<Reserve> for u8 {
    fn from(reserve: Reserve) -> u8 {
        reserve.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a reserve is from 1 to 100 percent of the week, not {0}")]
pub struct ReserveOutOfRange(pub u8);

/// It never carries the token, which only the hub and the workers it hands it to have.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldLogin {
    pub connected_at_ms: i64,
    /// When it stops working at the latest, by the hub's clock, if the hub knows. One made before it was connected
    /// ends sooner.
    #[serde(default)]
    pub ends_at_ms: Option<i64>,
}

impl HeldLogin {
    /// A client asking by its own clock is off by however far it is from the hub's.
    pub fn works_at(&self, now_ms: i64) -> bool {
        self.ends_at_ms.is_none_or(|ends_at_ms| ends_at_ms > now_ms)
    }
}

impl Account {
    /// The hub also needs the login's token, which a client can't see, so it can still refuse one.
    pub fn works_for(&self, kind: AgentKind, now_ms: i64) -> bool {
        self.login_agent == Some(kind) && self.held_login.is_some_and(|held| held.works_at(now_ms))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccountSource {
    /// The agent's CLI's own credentials on its machine. The hub learns whose they are only from the worker, after
    /// each launch.
    Ambient,
    Hub,
    #[serde(other)]
    Unknown,
}

/// A worker keeps it only while the agent or the call it came with runs. A provider that carries a worker's
/// stream passes it on unread.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentLogin {
    /// Either the agent CLI's own token or short-lived access to a plan. Only the hub can renew it.
    #[n(1)]
    pub token: LoginToken,
}

crate::tokens!(
    /// All it takes to use the account.
    #[rrpc::message(transparent)]
    LoginToken,
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct UsageLimit {
    pub window: LimitWindow,
    /// `None` for any window but [`LimitWindow::ModelSevenDays`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelLabel>,
    /// From 0 to 100.
    pub used_percent: u8,
    #[serde(default)]
    pub resets_at_ms: Option<i64>,
    /// By the hub's clock, which the hub adds as it keeps it. `None` from the agent, and in an [`Account`]'s record.
    #[serde(default)]
    pub heard_at_ms: Option<i64>,
}

impl UsageLimit {
    pub fn left_percent(&self) -> u8 {
        100_u8.saturating_sub(self.used_percent)
    }
}

/// Shortest first, with one model's own week after the week of all of them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum LimitWindow {
    FiveHours,
    SevenDays,
    /// The week's use of only one model. When it runs out, that model stops while the others go on.
    ModelSevenDays,
    #[serde(other)]
    Unknown,
}

/// A model as its provider labels it for people, such as `Fable`. Not a [`ModelName`](super::ModelName), which is what
/// an agent is asked to run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct ModelLabel(String);

impl ModelLabel {
    pub fn new(label: impl Into<String>) -> Self {
        Self(label.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModelLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HeardLimits;

    #[test]
    fn whats_left_of_a_limit_is_the_rest_of_it() {
        let limit = |used_percent| UsageLimit {
            window: LimitWindow::SevenDays,
            model: None,
            used_percent,
            resets_at_ms: None,
            heard_at_ms: None,
        };

        assert_eq!(limit(4).left_percent(), 96);
        assert_eq!(limit(100).left_percent(), 0);
        assert_eq!(limit(140).left_percent(), 0);
    }

    #[test]
    fn a_reserve_is_from_one_to_all_of_the_week_and_an_account_is_in_it_once_its_week_is_down_to_it() {
        let week = |used_percent, resets_at_ms| UsageLimit {
            window: LimitWindow::SevenDays,
            model: None,
            used_percent,
            resets_at_ms,
            heard_at_ms: None,
        };

        assert_eq!([0, 1, 100, 101].map(Reserve::new), [None, Reserve::new(1), Some(Reserve::ALL), None]);
        assert!(serde_json::from_str::<Reserve>("0").is_err());
        assert!(serde_json::from_str::<Reserve>("101").is_err());
        assert_eq!(serde_json::to_string(&Reserve::new(25)).unwrap(), "25");
        let in_reserve =
            |reserve, limits: Vec<UsageLimit>| HeardLimits(&limits).in_reserve(Reserve::new(reserve), 1_000);
        assert!(!in_reserve(25, vec![week(74, Some(2_000))]), "26% left of a quarter reserved");
        assert!(in_reserve(25, vec![week(75, Some(2_000))]), "down to it");
        assert!(!in_reserve(25, vec![week(90, Some(1_000))]), "a week that has started again since");
        assert!(!in_reserve(25, Vec::new()), "a week nobody has heard");
        assert!(!HeardLimits(&[week(100, None)]).in_reserve(None, 1_000), "none reserved");
    }

    #[test]
    fn an_account_that_says_nothing_still_reads_and_a_newer_window_is_unknown() {
        assert_eq!(serde_json::from_str::<AgentAccount>("{}").unwrap(), AgentAccount::default());
        let newer: UsageLimit = serde_json::from_str(r#"{"window":"thirty_days","used_percent":3}"#).unwrap();

        assert_eq!(newer.window, LimitWindow::Unknown);
    }

    #[test]
    fn a_models_week_names_its_model_on_the_wire_and_another_window_says_nothing_of_one() {
        let week = UsageLimit {
            window: LimitWindow::SevenDays,
            model: None,
            used_percent: 4,
            resets_at_ms: None,
            heard_at_ms: None,
        };
        let fables = UsageLimit { window: LimitWindow::ModelSevenDays, model: Some(ModelLabel::new("Fable")), ..week };

        assert_eq!(
            serde_json::to_value(&fables).unwrap(),
            serde_json::json!({"window": "model_seven_days", "model": "Fable", "used_percent": 4, "resets_at_ms": null,
                "heard_at_ms": null})
        );
        assert!(serde_json::to_value(&week).unwrap().get("model").is_none());
    }

    #[test]
    fn an_account_record_that_says_only_who_it_is_still_reads() {
        let account: Account = serde_json::from_str(r#"{"id":"claude-1","rev":3}"#).unwrap();

        assert_eq!(account.id, AccountId::from("claude-1"));
        assert_eq!((account.name, account.login_agent, account.held_login), (None, None, None));
        assert_eq!((account.used_at_ms, account.reserve, account.rev), (None, None, Rev::new(3)));
    }

    #[test]
    fn windows_sort_shortest_first() {
        let mut windows = [LimitWindow::SevenDays, LimitWindow::FiveHours];
        windows.sort();

        assert_eq!(windows, [LimitWindow::FiveHours, LimitWindow::SevenDays]);
    }
}

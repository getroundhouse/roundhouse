use serde::{Deserialize, Serialize};

use super::ids::ids;
use super::{ModelName, Reserve};

ids!(
    /// What names one of an account's limits, such as `seven_days`: the same each time it's heard, and unlike any
    /// other of the account's.
    #[rrpc::message(transparent)]
    LimitId,
);

/// One thing an account can run out of, as its provider counts it. Nothing is said of what kinds there are: a limit
/// is known by its ID, and shown and acted on by what it says of itself.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// A later reading replaces an earlier one with the same ID.
    #[n(1)]
    pub id: LimitId,
    /// What its provider calls the thing it limits, such as `Fable` or `Gemini models`, which is said after how long
    /// it counts over. `None` for one over all the account does.
    #[n(2)]
    pub label: Option<String>,
    /// The heading its provider lists it under, such as `Gemini models`.
    #[n(3)]
    pub group: Option<String>,
    #[n(4)]
    pub amount: Amount,
    /// How long it counts over, where the agent says.
    #[n(5)]
    pub window_minutes: Option<u32>,
    /// When it's whole again. `None` where the agent doesn't say, as for one nothing has been used of.
    #[n(6)]
    pub resets_at_ms: Option<i64>,
    #[n(7)]
    pub covers: Covers,
    #[n(8)]
    pub at_zero: AtZero,
    /// By the hub's clock, which the hub adds as it keeps it. `None` from the agent.
    #[n(9)]
    pub heard_at_ms: Option<i64>,
}

/// How a limit says what's left of it. Only a percent is drawn as a bar, reserved from, or placed by.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Amount {
    /// A share of a whole its provider doesn't size.
    #[n(1)]
    Share {
        /// From 0 to 100.
        #[n(1)]
        used_percent: u8,
    },
    /// An amount in its provider's own unit, as the agent words what's left, such as `$12.40` or `188 requests`.
    #[n(2)]
    Balance {
        #[n(1)]
        left: String,
        /// Where it has a whole, such as a month's allowance. A balance that doesn't say is never taken to be spent.
        #[n(2)]
        used_percent: Option<u8>,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// Which of the account's chats count toward a limit.
#[rrpc::message(open = Self::Other)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "of", rename_all = "snake_case")]
pub enum Covers {
    #[n(1)]
    Account,
    /// Only chats on these models, which the adapter lists by the names its agent is asked to run.
    #[n(2)]
    Models {
        #[n(1)]
        models: Vec<ModelName>,
    },
    /// Something the hub can't match to a chat, such as one surface, or a model its agent names only by a label.
    #[serde(other)]
    #[n(3)]
    Other,
}

/// What becomes of the chats a limit covers once none of it is left.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AtZero {
    /// They can't go on until it's whole again.
    #[n(1)]
    Stops,
    /// They go on, as where the account pays for more, or it's a balance drawn on only once another limit is spent.
    #[n(2)]
    Continues,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl Limit {
    /// `None` for a balance with no whole, and for an amount this build can't read.
    pub fn left_percent(&self) -> Option<u8> {
        let used = match &self.amount {
            Amount::Share { used_percent } => Some(*used_percent),
            Amount::Balance { used_percent, .. } => *used_percent,
            Amount::Unknown => None,
        };
        used.map(|used| 100_u8.saturating_sub(used))
    }

    /// Over all the account does, counted over this long.
    pub fn is_the_accounts(&self, window_minutes: u32) -> bool {
        self.covers == Covers::Account && self.window_minutes == Some(window_minutes)
    }

    /// One whose window has ended since it was heard has started again, so what it says is no longer so.
    pub fn current(&self, now_ms: i64) -> bool {
        self.resets_at_ms.is_none_or(|at_ms| at_ms > now_ms)
    }
}

pub const FIVE_HOURS: u32 = 5 * 60;
pub const A_WEEK: u32 = 7 * 24 * 60;

/// What any agent under an account last heard of its limits, shortest window first. The hub places chats by these
/// rules, as a client on 6 says them by [`HeardLimits`](super::HeardLimits)'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits<'a>(pub &'a [Limit]);

impl<'a> Limits<'a> {
    /// The limit a reserve is kept of and a new chat is placed by: the account's own share of seven days. `None`
    /// until an agent has heard it, and once it has started again, by the clock of whoever asks.
    pub fn week(self, now_ms: i64) -> Option<&'a Limit> {
        self.0
            .iter()
            .filter(|limit| limit.left_percent().is_some())
            .find(|limit| limit.is_the_accounts(A_WEEK))
            .filter(|week| week.current(now_ms))
    }

    /// Those that keep the account's chats from going on just now.
    pub fn used_up(self, now_ms: i64) -> impl Iterator<Item = &'a Limit> {
        let spent = |limit: &&Limit| limit.at_zero == AtZero::Stops && limit.left_percent() == Some(0);
        self.0.iter().filter(move |limit| limit.current(now_ms)).filter(spent)
    }

    /// Never, for an account that reserves none, or whose week nobody has heard.
    pub fn in_reserve(self, reserve: Option<Reserve>, now_ms: i64) -> bool {
        match (reserve, self.week(now_ms).and_then(Limit::left_percent)) {
            (Some(reserve), Some(left)) => reserve.reached_at(left),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000;
    const LATER: i64 = 9_000;

    fn limit(id: &str, used_percent: u8, window_minutes: u32) -> Limit {
        Limit {
            id: id.into(),
            label: None,
            group: None,
            amount: Amount::Share { used_percent },
            window_minutes: Some(window_minutes),
            resets_at_ms: Some(LATER),
            covers: Covers::Account,
            at_zero: AtZero::Stops,
            heard_at_ms: None,
        }
    }

    fn models(names: &[&'static str]) -> Covers {
        Covers::Models { models: names.iter().map(|name| ModelName::named(name)).collect() }
    }

    fn ids(limits: impl Iterator<Item = impl std::borrow::Borrow<Limit>>) -> Vec<String> {
        limits.map(|limit| limit.borrow().id.to_string()).collect()
    }

    /// Two windows on the whole account, one model's own week, a week of one surface, and a balance the account goes
    /// on into once its week is spent.
    fn windows_a_models_week_and_credits() -> Vec<Limit> {
        vec![
            limit("five_hour", 12, FIVE_HOURS),
            Limit { at_zero: AtZero::Continues, ..limit("seven_day", 100, A_WEEK) },
            Limit {
                label: Some("Fable".into()),
                covers: models(&["fable", "claude-fable-5-2"]),
                ..limit("weekly_scoped/model/Fable", 100, A_WEEK)
            },
            Limit {
                label: Some("In the browser".into()),
                covers: Covers::Other,
                ..limit("weekly_scoped/surface/browser", 100, A_WEEK)
            },
            Limit {
                label: Some("Usage credits".into()),
                amount: Amount::Balance { left: "$12.40".into(), used_percent: None },
                window_minutes: None,
                resets_at_ms: None,
                at_zero: AtZero::Continues,
                ..limit("credits", 0, 0)
            },
        ]
    }

    /// Two windows of the account's limit on every model, and another model's own limit, which names no model a
    /// person would know it by and says nothing of how long it counts over.
    fn windows_by_minutes_and_a_limit_of_no_known_length() -> Vec<Limit> {
        vec![
            limit("codex/primary", 30, FIVE_HOURS),
            limit("codex/secondary", 55, A_WEEK),
            Limit { window_minutes: None, covers: Covers::Other, ..limit("codex_other/primary", 100, 0) },
        ]
    }

    /// Two groups of models, each with its own five hours and its own week. Nothing has been used of the second, so
    /// it says no time it starts again.
    fn two_groups_each_with_two_windows() -> Vec<Limit> {
        let gemini = || models(&["gemini-4-neon", "gemini-4-carbon"]);
        let others = || models(&["claude-opus-5-5", "gpt-6"]);
        let grouped = |id, group: &str, used, window, covers| Limit {
            group: Some(group.into()),
            covers,
            ..limit(id, used, window)
        };
        vec![
            grouped("gemini-5h", "Gemini models", 6, FIVE_HOURS, gemini()),
            grouped("gemini-weekly", "Gemini models", 28, A_WEEK, gemini()),
            Limit { resets_at_ms: None, ..grouped("3p-5h", "Claude and GPT models", 0, FIVE_HOURS, others()) },
            grouped("3p-weekly", "Claude and GPT models", 100, A_WEEK, others()),
        ]
    }

    #[test]
    fn each_agents_limits_keep_all_they_say_on_the_wire_and_as_the_hub_keeps_them() {
        for limits in [
            windows_a_models_week_and_credits(),
            windows_by_minutes_and_a_limit_of_no_known_length(),
            two_groups_each_with_two_windows(),
        ] {
            let sent: Vec<Limit> = rrpc::decode(&rrpc::encode(&limits).unwrap()).unwrap();
            let kept: Vec<Limit> = serde_json::from_str(&serde_json::to_string(&limits).unwrap()).unwrap();

            assert_eq!((sent, kept), (limits.clone(), limits));
        }
    }

    #[test]
    fn a_newer_word_for_how_much_what_it_covers_or_what_it_does_at_zero_decides_nothing() {
        #[rrpc::message]
        enum NewerCovers {
            #[n(9)]
            Organization,
        }
        #[rrpc::message]
        enum NewerAtZero {
            #[n(9)]
            Slows,
        }
        #[rrpc::message]
        enum NewerAmount {
            #[n(9)]
            Counted {
                #[n(1)]
                left: u64,
            },
        }

        let covers: Covers = rrpc::decode(&rrpc::encode(NewerCovers::Organization).unwrap()).unwrap();
        let at_zero: AtZero = rrpc::decode(&rrpc::encode(NewerAtZero::Slows).unwrap()).unwrap();
        let amount: Amount = rrpc::decode(&rrpc::encode(NewerAmount::Counted { left: 0 }).unwrap()).unwrap();
        let counted = Limit { amount, ..limit("requests", 0, A_WEEK) };
        let pool = Limit { covers, ..limit("pool", 40, A_WEEK) };
        let slowed = Limit { at_zero, ..limit("slowed", 100, FIVE_HOURS) };

        assert_eq!((&pool.covers, slowed.at_zero), (&Covers::Other, AtZero::Unknown));
        assert_eq!((&counted.amount, counted.left_percent()), (&Amount::Unknown, None));
        let limits = [counted, pool, slowed];
        assert!(ids(Limits(&limits).used_up(NOW)).is_empty());
        assert_eq!(Limits(&limits).week(NOW), None);
    }

    #[test]
    fn the_week_is_the_accounts_own_share_of_seven_days_until_it_starts_again() {
        let claude = windows_a_models_week_and_credits();
        let agy = two_groups_each_with_two_windows();
        let by_minutes = windows_by_minutes_and_a_limit_of_no_known_length();

        assert_eq!(ids(Limits(&claude).week(NOW).into_iter()), ["seven_day"]);
        assert_eq!(ids(Limits(&by_minutes).week(NOW).into_iter()), ["codex/secondary"]);
        assert_eq!(Limits(&agy).week(NOW), None, "neither group's week is the whole account's");
        assert_eq!(Limits(&claude).week(LATER), None);
        assert_eq!(Limits(&[]).week(NOW), None);
    }

    #[test]
    fn a_reserve_is_reached_once_the_week_is_down_to_it() {
        let week = |used_percent, resets_at_ms| Limit { resets_at_ms, ..limit("seven_day", used_percent, A_WEEK) };
        let in_reserve = |reserve, limits: Vec<Limit>| Limits(&limits).in_reserve(Reserve::new(reserve), NOW);

        assert!(!in_reserve(25, vec![week(74, Some(LATER))]), "26% left of a quarter reserved");
        assert!(in_reserve(25, vec![week(75, Some(LATER))]), "down to it");
        assert!(!in_reserve(25, vec![week(90, Some(NOW))]), "a week that has started again since");
        assert!(!in_reserve(25, Vec::new()), "a week nobody has heard");
        assert!(!in_reserve(25, vec![limit("five_hour", 100, FIVE_HOURS)]), "only the week has a reserve");
        assert!(!Limits(&[week(100, None)]).in_reserve(None, NOW), "none reserved");
    }

    #[test]
    fn any_spent_limit_that_stops_its_chats_is_used_up_until_it_starts_again() {
        let claude = windows_a_models_week_and_credits();
        let agy = two_groups_each_with_two_windows();
        let balance = |used_percent| Limit {
            amount: Amount::Balance { left: "$0.00".into(), used_percent },
            ..limit("prepaid", 0, A_WEEK)
        };

        assert_eq!(
            ids(Limits(&claude).used_up(NOW)),
            ["weekly_scoped/model/Fable", "weekly_scoped/surface/browser"],
            "the week goes on into credits, and a balance that gives no share is never taken to be spent"
        );
        assert_eq!(ids(Limits(&agy).used_up(NOW)), ["3p-weekly"]);
        assert!(ids(Limits(&claude).used_up(LATER)).is_empty());
        assert!(ids(Limits(&[balance(None)]).used_up(NOW)).is_empty());
        assert_eq!(ids(Limits(&[balance(Some(100))]).used_up(NOW)), ["prepaid"]);
    }
}

use serde::{Deserialize, Serialize};

use crate::model::ModelName;
use crate::model::ids::ids;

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
    /// The heading it's listed under, its provider's where it has one, such as `Gemini models`.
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
    /// `Other` from a worker that doesn't say, and for one kept from before any did.
    #[n(10)]
    #[cbor(default)]
    #[serde(default)]
    pub standing: Standing,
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

/// Which of an account's limits to show where there's room for one or two, as its agent's adapter says.
#[rrpc::message(open = Self::Other)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// The one to go by, such as the account's week.
    #[n(1)]
    Primary,
    /// The one shown beside it, such as the account's five hours.
    #[n(2)]
    Secondary,
    #[default]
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

    /// Whether a chat on `model` spends from it. Never for one that doesn't say which models it covers.
    pub fn covers_model(&self, model: &ModelName) -> bool {
        match &self.covers {
            Covers::Account => true,
            Covers::Models { models } => models.contains(model),
            Covers::Other => false,
        }
    }

    /// One whose window has ended since it was heard has started again, so what it says is no longer so.
    pub fn current(&self, now_ms: i64) -> bool {
        self.resets_at_ms.is_none_or(|at_ms| at_ms > now_ms)
    }
}

pub const FIVE_HOURS: u32 = 5 * 60;
pub const A_WEEK: u32 = 7 * 24 * 60;

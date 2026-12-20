//! An account's limits in the form the hub keeps and lists them.

use crate::client::account_limits::{Heard, OfAccount};
use crate::model::AccountId;
use crate::model::limits::{A_WEEK, Amount, AtZero, Covers, Limit};

/// A share of all the account does, counted over `window_minutes`.
pub fn share(window_minutes: u32, used_percent: u8, resets_at_ms: i64) -> Limit {
    Limit {
        id: format!("{window_minutes}-minutes").into(),
        label: None,
        group: None,
        amount: Amount::Share { used_percent },
        window_minutes: Some(window_minutes),
        resets_at_ms: Some(resets_at_ms),
        covers: Covers::Account,
        at_zero: AtZero::Stops,
        heard_at_ms: None,
    }
}

/// The week of one model, which its agent names only by `label`.
pub fn models_week(label: &str, used_percent: u8, resets_at_ms: i64) -> Limit {
    Limit {
        id: format!("seven_days/{label}").into(),
        label: Some(label.to_string()),
        covers: Covers::Other,
        ..share(A_WEEK, used_percent, resets_at_ms)
    }
}

/// What a client is told of each of `accounts`.
pub fn heard<A: Into<AccountId>>(accounts: impl IntoIterator<Item = (A, Vec<Limit>)>) -> Heard {
    let of = |(account, limits): (A, Vec<Limit>)| OfAccount { account: account.into(), limits };
    let mut accounts: Vec<OfAccount> = accounts.into_iter().map(of).collect();
    accounts.sort_by(|a, b| a.account.cmp(&b.account));
    Heard { accounts, ..Heard::default() }
}

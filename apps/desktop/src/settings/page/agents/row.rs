use client_core::records::Snapshot;
use protocol::model::Account;

use super::words;

pub(super) fn changes_at_ms<'a>(
    records: &Snapshot,
    accounts: impl Iterator<Item = &'a Account>,
    now_ms: i64,
    next_day_at_ms: Option<i64>,
) -> Option<i64> {
    let mut at_ms = Vec::new();
    let mut says_a_day = false;
    for account in accounts {
        let held = account.held_login.filter(|held| held.ends_at_ms.is_some_and(|ends_at_ms| ends_at_ms > now_ms));
        let heard = records.account_limits(account).0.iter();
        let resets = heard.filter_map(|limit| limit.resets_at_ms).filter(|at_ms| *at_ms > now_ms);
        says_a_day |= account.used_at_ms.is_some() || held.is_some() || resets.clone().next().is_some();
        let ends = held.iter().flat_map(|held| [words::warns_from_ms(held), held.ends_at_ms]).flatten();
        at_ms.extend(ends.chain(resets).filter(|at_ms| *at_ms > now_ms));
    }
    at_ms.extend(next_day_at_ms.filter(|_| says_a_day));
    at_ms.into_iter().min()
}

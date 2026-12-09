//! What's left of a week is gone once it starts again, so an account whose week starts again sooner has more to spare
//! for each hour, and the chats already on an account share what it has.

use std::collections::HashMap;

use protocol::model::{Account, AccountId, AgentKind, HeardLimits, Reserve, UsageLimit};

/// An account with none here is taken to have all of its week, as a new one.
pub(crate) type Heard = HashMap<AccountId, Vec<UsageLimit>>;

const WEEK_HOURS: f64 = 7.0 * 24.0;

/// The fewest hours a week is taken to have left, so one about to start again isn't taken to have all but endless
/// usage to spare for each hour, which would put every chat on it in its last minutes.
const FEWEST_HOURS: f64 = 1.0;

const HOUR_MS: f64 = 60.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Candidate<'a> {
    pub(crate) account: &'a Account,
    pub(crate) limits: &'a [UsageLimit],
    pub(crate) working: usize,
}

/// `None` when none has usage to spare. Ties go to fewer chats at work, then the first by ID, so the same records
/// always give the same account.
pub(crate) fn choose<'a>(agent: AgentKind, candidates: &[Candidate<'a>], now_ms: i64) -> Option<&'a AccountId> {
    let scored = candidates.iter().filter_map(|candidate| Some((spare(agent, candidate, now_ms)?, candidate)));
    let best = scored.max_by(|(a, x), (b, y)| {
        a.total_cmp(b).then_with(|| y.working.cmp(&x.working)).then_with(|| y.account.id.cmp(&x.account.id))
    });
    best.map(|(_, candidate)| &candidate.account.id)
}

/// What's spare of the account's limit, in percent of the week for each hour until it starts again, shared among its
/// chats and the one to put on it. `None` where its login isn't one added for the kind that works, or there's none to
/// spare beyond what it reserves. A limit that has started again since it was heard is all there.
fn spare(agent: AgentKind, candidate: &Candidate<'_>, now_ms: i64) -> Option<f64> {
    let (account, limits) = (candidate.account, HeardLimits(candidate.limits));
    if !account.works_for(agent, now_ms) || limits.used_up(now_ms).next().is_some() {
        return None;
    }
    let week = limits.week(now_ms);
    let left = week.map_or(100, protocol::model::UsageLimit::left_percent);
    // All of it reserved is reached at any amount left.
    if account.reserve.is_some_and(|reserve| reserve.reached_at(left)) {
        return None;
    }
    let reserved = account.reserve.map_or(0, Reserve::percent);
    let hours = week.and_then(|week| week.resets_at_ms).map_or(WEEK_HOURS, |at_ms| hours_until(at_ms, now_ms));
    Some(f64::from(left - reserved) / hours.max(FEWEST_HOURS) / to_share(candidate.working))
}

#[expect(clippy::cast_precision_loss, reason = "a week in milliseconds is far within an f64's exact integers")]
fn hours_until(at_ms: i64, now_ms: i64) -> f64 {
    (at_ms - now_ms) as f64 / HOUR_MS
}

#[expect(clippy::cast_precision_loss, reason = "the chats of a hub are far fewer than an f64 counts exactly")]
fn to_share(working: usize) -> f64 {
    (working + 1) as f64
}

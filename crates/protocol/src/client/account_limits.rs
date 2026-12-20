//! Each account's limits on Client 7. Clients on 6 read them from the records feed, as `account_limits`.

use crate::model::limits::{Limit, Limits};
use crate::model::{AccountId, Rev};

#[rrpc::service]
pub trait AccountLimits {
    /// What agents under each account last heard. An account none has heard of isn't listed.
    #[subscription]
    fn heard() -> State<Heard, Heard>;
}

/// By account, each one's limits with the shortest window first.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub accounts: Vec<OfAccount>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfAccount {
    #[n(1)]
    pub account: AccountId,
    #[n(2)]
    pub limits: Vec<Limit>,
}

impl Heard {
    pub fn of(&self, account: &AccountId) -> Limits<'_> {
        let found = self.accounts.binary_search_by(|of| of.account.cmp(account)).ok();
        Limits(found.map_or(&[], |at| self.accounts[at].limits.as_slice()))
    }
}

impl rrpc::Apply<Self> for Heard {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        let in_order = self.accounts.windows(2).all(|pair| pair[0].account < pair[1].account);
        let told_apart = self.accounts.iter().all(|of| {
            of.limits.iter().enumerate().all(|(at, limit)| of.limits[..at].iter().all(|other| other.id != limit.id))
        });
        if self.through.get() != through || !in_order || !told_apart {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: Self, through: u64) -> rrpc::Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }

    fn progress(&mut self, through: u64) -> rrpc::Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::limits::{Amount, AtZero, Covers};

    fn limit(id: &str) -> Limit {
        Limit {
            id: id.into(),
            label: None,
            group: None,
            amount: Amount::Share { used_percent: 40 },
            window_minutes: Some(7 * 24 * 60),
            resets_at_ms: Some(9_000),
            covers: Covers::Account,
            at_zero: AtZero::Stops,
            heard_at_ms: Some(1_000),
        }
    }

    fn of(account: &str, ids: &[&str]) -> OfAccount {
        OfAccount { account: account.into(), limits: ids.iter().map(|id| limit(id)).collect() }
    }

    fn heard(accounts: Vec<OfAccount>) -> Heard {
        Heard { through: Rev::new(4), accounts }
    }

    #[test]
    fn every_accounts_limits_come_whole_and_are_found_by_account() {
        let sent = heard(vec![of("claude-1", &["five_hour", "seven_day"]), of("codex-1", &["codex/secondary"])]);

        let mut read: Heard = rrpc::decode(&rrpc::encode(&sent).unwrap()).unwrap();

        assert_eq!(read, sent);
        assert_eq!(rrpc::Apply::validate(&read, 4), Ok(()));
        assert_eq!(read.of(&"codex-1".into()).0, [limit("codex/secondary")]);
        assert!(read.of(&"claude-2".into()).0.is_empty());

        let next = Heard { through: Rev::new(5), accounts: vec![of("codex-1", &["codex/primary"])] };
        rrpc::Apply::apply(&mut read, next.clone(), 5).unwrap();
        assert_eq!(read, next);

        rrpc::Apply::progress(&mut read, 7).unwrap();
        assert_eq!(read, Heard { through: Rev::new(7), ..next }, "nothing heard anew, as of later");
    }

    #[test]
    fn limits_no_reader_could_tell_apart_are_refused() {
        let twice = heard(vec![of("claude-1", &["seven_day", "seven_day"])]);
        let out_of_order = heard(vec![of("codex-1", &["a"]), of("claude-1", &["a"])]);
        let same_account_twice = heard(vec![of("claude-1", &["a"]), of("claude-1", &["b"])]);

        for refused in [twice, out_of_order, same_account_twice] {
            assert_eq!(rrpc::Apply::validate(&refused, 4), Err(rrpc::Error::Malformed));
        }
        assert_eq!(rrpc::Apply::validate(&heard(vec![of("claude-1", &["a"])]), 5), Err(rrpc::Error::Malformed));
    }
}

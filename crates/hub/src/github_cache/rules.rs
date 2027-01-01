use std::collections::HashMap;
use std::time::Duration;

use github::{Rules, RulesRead};
use protocol::model::{BranchName, GithubRepositoryName};

use super::file::Row;
use super::kept::{KEPT_FOR, millis};
use super::keys::{BranchOf, Facet, Subject};

#[derive(Default)]
pub(super) struct KeptRules(HashMap<BranchOf, KeptRule>);

struct KeptRule {
    rules: Rules,
    read_at_ms: i64,
    asked_at_ms: i64,
}

impl KeptRule {
    fn fresh(&mut self, fresh_for: Duration, now_ms: i64) -> Option<Rules> {
        if now_ms - self.read_at_ms >= millis(fresh_for) {
            return None;
        }
        self.asked_at_ms = now_ms;
        Some(self.rules.clone())
    }
}

impl KeptRules {
    pub(super) fn load(&mut self, branch: &BranchOf, row: &Row) {
        let Ok(rules) = serde_json::from_str(&row.said) else { return };
        let kept = KeptRule { rules, read_at_ms: row.read_at_ms, asked_at_ms: row.read_at_ms };
        self.0.insert(branch.clone(), kept);
    }

    pub(super) fn for_branch(&mut self, key: &BranchOf, fresh_for: Duration, now_ms: i64) -> Option<Rules> {
        self.0.get_mut(key)?.fresh(fresh_for, now_ms)
    }

    /// Before querying GitHub we don't yet know the destination branches.
    pub(super) fn known(
        &mut self,
        repository: &GithubRepositoryName,
        fresh_for: Duration,
        now_ms: i64,
    ) -> Vec<(BranchName, Rules)> {
        self.0
            .iter_mut()
            .filter(|(branch, _)| branch.repository().eq_ignore_ascii_case(repository.as_str()))
            .filter_map(|(branch, kept)| Some((branch.branch().clone(), kept.fresh(fresh_for, now_ms)?)))
            .collect()
    }

    pub(super) fn keep(&mut self, read: RulesRead, read_at_ms: i64, now_ms: i64) -> Option<Row> {
        let RulesRead { repository, branch, rules } = read;
        let key = BranchOf::new(&repository, branch);
        if self.0.get(&key).is_some_and(|kept| kept.read_at_ms > read_at_ms) {
            return None;
        }
        let row = Row::new(Subject::Branch(key.clone()), Facet::Rules, &rules, read_at_ms);
        self.0.insert(key, KeptRule { rules, read_at_ms, asked_at_ms: now_ms });
        row
    }

    pub(super) fn forget_unasked(&mut self, now_ms: i64, forgotten: &mut Vec<(Subject, Facet)>) {
        self.0.retain(|branch, kept| {
            let keep = now_ms - kept.asked_at_ms < millis(KEPT_FOR);
            if !keep {
                forgotten.push((Subject::Branch(branch.clone()), Facet::Rules));
            }
            keep
        });
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by_ms: i64) {
        for kept in self.0.values_mut() {
            kept.read_at_ms -= by_ms;
            kept.asked_at_ms -= by_ms;
        }
    }
}

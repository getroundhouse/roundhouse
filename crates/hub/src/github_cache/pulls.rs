use std::collections::{HashMap, HashSet};
use std::time::Duration;

use github::{Checks, FacetsRead, PullFacets, PullRead};
use protocol::model::{CommitId, History, IssueNumber, Read};
use serde::de::DeserializeOwned;

use super::file::Row;
use super::kept::{KEPT_FOR, millis};
use super::keys::{Facet, Item, StackOf, Subject};
use super::rules::KeptRules;
use super::stacks::{Place, StackDetail, Stacks};
use super::summary::Kept;
use super::told::Update;

/// Read the PR and its stack together so even a summary-only refresh has one effect on all their callers.
#[derive(Default)]
pub(super) struct Records {
    pub(super) items: HashMap<Item, Kept>,
    pulls: HashMap<Item, Pull>,
    stacks: Stacks,
    pub(super) rules: KeptRules,
}

#[derive(Default)]
struct Pull {
    history: Option<Read<History>>,
    stack: Option<Read<Place>>,
    checks: Option<Read<Checks>>,
    asked_at_ms: i64,
}

impl Pull {
    fn stack(&self) -> Option<&StackOf> {
        self.stack.as_ref()?.said.stack()
    }

    fn checks_for(&self, head: &CommitId) -> Option<&Read<Checks>> {
        self.checks.as_ref().filter(|checks| &checks.said.head == head)
    }
}

fn read<T: DeserializeOwned>(row: &Row) -> Option<Read<T>> {
    Some(Read { said: serde_json::from_str(&row.said).ok()?, read_at_ms: row.read_at_ms })
}

impl Records {
    pub(super) fn load(&mut self, row: &Row) {
        if let (Subject::Branch(branch), Facet::Rules) = (&row.subject, row.facet) {
            return self.rules.load(branch, row);
        }
        if let (Subject::Stack(key), Facet::Membership) = (&row.subject, row.facet) {
            return self.stacks.load(key, row);
        }
        let Subject::Item(item) = &row.subject else { return };
        if matches!(row.facet, Facet::Brief | Facet::Summary) {
            return self.items.entry(item.clone()).or_default().load(row);
        }
        let pull = self.pulls.entry(item.clone()).or_default();
        pull.asked_at_ms = pull.asked_at_ms.max(row.read_at_ms);
        match row.facet {
            Facet::History => pull.history = read(row),
            Facet::Stack => {
                pull.stack = read::<Place>(row)
                    .filter(|place| place.said.stack().is_none_or(|stack| stack.in_repository_of(item)));
            }
            Facet::Checks => pull.checks = read(row),
            Facet::Brief | Facet::Summary | Facet::Rules | Facet::Membership => {}
        }
        if pull.history.is_none() && pull.stack.is_none() && pull.checks.is_none() {
            self.pulls.remove(item);
        }
    }

    pub(super) fn has_details(&mut self, item: &Item, url: &str, now_ms: i64) -> bool {
        let Some(member) = self.items.get_mut(item).and_then(|kept| kept.linked(url, now_ms)) else { return false };
        let number = member.number;
        let Some(pull) = self.pulls.get_mut(item) else { return false };
        pull.asked_at_ms = now_ms;
        pull.history.is_some()
            && pull.checks_for(&member.head).is_some()
            && pull.stack.as_ref().is_some_and(|place| self.stacks.available(place, number, &self.items))
    }

    pub(super) fn known(
        &mut self,
        item: &Item,
        detail: StackDetail,
        now_ms: i64,
        fresh_for: Option<Duration>,
    ) -> Option<PullRead> {
        let kept = self.items.get_mut(item)?;
        let mut pr = kept.pull()?;
        kept.asked_at_ms = Some(now_ms);
        let Some(pull) = self.pulls.get_mut(item) else {
            return fresh_for.is_none().then_some(pr);
        };
        pull.asked_at_ms = now_ms;
        let checks = pull.checks_for(&pr.summary.said.head);
        if let Some(fresh_for) = fresh_for {
            let oldest = pr
                .summary
                .read_at_ms
                .min(pull.history.as_ref()?.read_at_ms)
                .min(pull.stack.as_ref()?.read_at_ms)
                .min(checks?.read_at_ms);
            if now_ms - oldest >= millis(fresh_for) {
                return None;
            }
        }
        pr.history.clone_from(&pull.history);
        if let Some(place) = &pull.stack
            && let Some(said) = self.stacks.resolve(place, &pr, &self.items, detail)
        {
            pr.stack = Some(Read { said, read_at_ms: place.read_at_ms });
        }
        if fresh_for.is_some() {
            pr.stack.as_ref()?;
        }
        pr.checks = checks.cloned();
        Some(pr)
    }

    pub(super) fn keep(&mut self, read: Vec<FacetsRead>, update: &mut Update) {
        let mut seen = HashSet::new();
        for FacetsRead { repository, number, facets, read_at_ms } in read {
            let Ok(number) = IssueNumber::try_from(number.get()) else { continue };
            let item = Item::new(&repository, number);
            let PullFacets { summary, history, stack, membership, checks } = facets;
            let key = membership.map(|membership| {
                let key = StackOf::new(&item, membership.id.clone());
                if seen.insert((key.clone(), read_at_ms)) {
                    self.stacks.keep(&key, stack.destination.clone(), &membership, read_at_ms, &mut self.items, update);
                }
                key
            });
            let place = Place::new(key, stack, summary);
            let pull = self.pulls.entry(item.clone()).or_default();
            if pull.history.as_ref().is_some_and(|kept| kept.read_at_ms > read_at_ms) {
                continue;
            }
            update.rows.extend(Row::new(Subject::Item(item.clone()), Facet::History, &history, read_at_ms));
            update.rows.extend(Row::new(Subject::Item(item.clone()), Facet::Stack, &place, read_at_ms));
            update.rows.extend(Row::new(Subject::Item(item.clone()), Facet::Checks, &checks, read_at_ms));
            *pull = Pull {
                history: Some(Read { said: history, read_at_ms }),
                stack: Some(Read { said: place, read_at_ms }),
                checks: Some(Read { said: checks, read_at_ms }),
                asked_at_ms: read_at_ms,
            };
            update.told.kept.insert(item);
        }
        self.stacks.changed_by(update);
        if !update.changed.is_empty() {
            update.told.stack_changed = self
                .pulls
                .iter()
                .filter(|(_, pull)| pull.stack().is_some_and(|key| update.changed.contains(key)))
                .map(|(item, _)| item.clone())
                .collect();
        }
    }

    pub(super) fn forget_unasked(&mut self, now_ms: i64, forgotten: &mut Vec<(Subject, Facet)>) {
        self.rules.forget_unasked(now_ms, forgotten);
        self.pulls.retain(|item, pull| {
            let keep = now_ms - pull.asked_at_ms < millis(KEPT_FOR);
            if !keep {
                let facets = [Facet::History, Facet::Stack, Facet::Checks];
                forgotten.extend(facets.map(|facet| (Subject::Item(item.clone()), facet)));
            }
            keep
        });
        let used = self.pulls.values().filter_map(Pull::stack).collect();
        let members = self.stacks.forget_unused(&used, forgotten);
        self.items.retain(|item, kept| {
            if let Some(asked_at_ms) = kept.asked_at_ms {
                if now_ms - asked_at_ms < millis(KEPT_FOR) {
                    return true;
                }
                kept.forget_summary();
                forgotten.push((Subject::Item(item.clone()), Facet::Summary));
            }
            if members.contains(item) {
                return true;
            }
            if kept.brief().is_some() {
                forgotten.push((Subject::Item(item.clone()), Facet::Brief));
            }
            false
        });
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by: i64) {
        self.rules.age(by);
        self.stacks.age(by);
        for kept in self.items.values_mut() {
            kept.age(by);
        }
        for pull in self.pulls.values_mut() {
            for read_at_ms in [
                pull.history.as_mut().map(|read| &mut read.read_at_ms),
                pull.stack.as_mut().map(|read| &mut read.read_at_ms),
                pull.checks.as_mut().map(|read| &mut read.read_at_ms),
            ]
            .into_iter()
            .flatten()
            {
                *read_at_ms -= by;
            }
            pull.asked_at_ms -= by;
        }
    }
}

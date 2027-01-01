use std::collections::{HashMap, HashSet};

use github::StackMembership;
use protocol::model::{BranchName, CommitId, PullRequestNumber, Read, Stack, StackMember, Summary};
use serde::{Deserialize, Serialize};

use super::file::Row;
use super::keys::{Facet, Item, StackOf, Subject};
use super::summary::Kept;
use super::told::Update;

#[derive(Clone, Copy)]
pub(super) enum StackDetail {
    Members,
    Dependencies,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Place {
    membership: Membership,
    comparison: Option<Comparison>,
}

#[derive(Serialize, Deserialize)]
enum Membership {
    /// GitHub can give the dependencies without all the fields needed to show the members.
    WithoutMembers {
        destination: BranchName,
        dependencies: Vec<PullRequestNumber>,
    },
    In(StackOf),
}

/// Whether these exact commits were in a line when GitHub compared them.
#[derive(Serialize, Deserialize)]
struct Comparison {
    head: CommitId,
    base: CommitId,
    linear: bool,
}

impl Place {
    pub(super) fn new(key: Option<StackOf>, stack: Stack, summary: Summary) -> Self {
        // GitHub compares the commits only for a PR with open dependencies.
        let comparison = stack.linear.filter(|_| !stack.dependencies.is_empty()).map(|linear| Comparison {
            head: summary.head,
            base: summary.base,
            linear,
        });
        let membership = match key {
            Some(key) => Membership::In(key),
            None => Membership::WithoutMembers { destination: stack.destination, dependencies: stack.dependencies },
        };
        Self { membership, comparison }
    }

    pub(super) fn stack(&self) -> Option<&StackOf> {
        match &self.membership {
            Membership::WithoutMembers { .. } => None,
            Membership::In(stack) => Some(stack),
        }
    }

    fn linear(&self, pr: &github::PullRead, dependencies: &[PullRequestNumber]) -> Option<bool> {
        if dependencies.is_empty() {
            return Some(true);
        }
        let compared = self.comparison.as_ref()?;
        (compared.head == pr.summary.said.head && compared.base == pr.summary.said.base).then_some(compared.linear)
    }
}

#[derive(Default)]
pub(super) struct Stacks(HashMap<StackOf, Read<Order>>);

#[derive(PartialEq, Eq)]
struct Order {
    destination: BranchName,
    members: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
struct StoredOrder {
    destination: BranchName,
    numbers: Vec<PullRequestNumber>,
}

impl StoredOrder {
    /// Build the lookup keys once, so a workspace refresh can borrow them throughout.
    fn in_repository(&self, key: &StackOf) -> Option<Order> {
        let members = self.numbers.iter().map(|&n| key.member(n)).collect::<Option<_>>()?;
        Some(Order { destination: self.destination.clone(), members })
    }
}

impl Stacks {
    pub(super) fn load(&mut self, key: &StackOf, row: &Row) {
        let Ok(order) = serde_json::from_str::<StoredOrder>(&row.said) else { return };
        let Some(said) = order.in_repository(key) else { return };
        self.0.insert(key.clone(), Read { said, read_at_ms: row.read_at_ms });
    }

    pub(super) fn keep(
        &mut self,
        key: &StackOf,
        destination: BranchName,
        membership: &StackMembership,
        read_at_ms: i64,
        items: &mut HashMap<Item, Kept>,
        update: &mut Update,
    ) {
        let numbers = membership.members.iter().map(|pr| pr.number).collect();
        let order = StoredOrder { destination, numbers };
        let Some(said) = order.in_repository(key) else { return };
        for (item, member) in said.members.iter().zip(&membership.members) {
            let kept = items.entry(item.clone()).or_default();
            kept.record_member(item, member, read_at_ms, update);
        }
        if self.0.get(key).is_some_and(|kept| kept.read_at_ms > read_at_ms) {
            return;
        }
        if let Some(kept) = self.0.get(key)
            && kept.said != said
        {
            update.changed.insert(key.clone());
        }
        update.rows.extend(Row::new(Subject::Stack(key.clone()), Facet::Membership, &order, read_at_ms));
        self.0.insert(key.clone(), Read { said, read_at_ms });
    }

    fn order(&self, key: &StackOf, number: PullRequestNumber, read_at_ms: i64) -> Option<&Order> {
        let kept = self.0.get(key)?;
        (kept.read_at_ms >= read_at_ms && kept.said.members.iter().any(|item| item.numbered(number)))
            .then_some(&kept.said)
    }

    pub(super) fn available(
        &self,
        place: &Read<Place>,
        number: PullRequestNumber,
        items: &HashMap<Item, Kept>,
    ) -> bool {
        let Some(key) = place.said.stack() else { return true };
        self.order(key, number, place.read_at_ms)
            .is_some_and(|order| order.members.iter().all(|item| member(item, items).is_some()))
    }

    pub(super) fn resolve(
        &self,
        place: &Read<Place>,
        pr: &github::PullRead,
        items: &HashMap<Item, Kept>,
        detail: StackDetail,
    ) -> Option<Stack> {
        let key = match &place.said.membership {
            Membership::WithoutMembers { destination, dependencies } => {
                return Some(Stack {
                    destination: destination.clone(),
                    linear: place.said.linear(pr, dependencies),
                    dependencies: dependencies.clone(),
                    members: None,
                });
            }
            Membership::In(key) => key,
        };
        let order = self.order(key, pr.number, place.read_at_ms)?;
        let members = order.members.iter().map(|item| member(item, items)).collect::<Option<Vec<_>>>()?;
        let dependencies = github::open_below(pr.number, members.iter().map(|m| (m.number, m.state)));
        Some(Stack {
            destination: order.destination.clone(),
            linear: place.said.linear(pr, &dependencies),
            dependencies,
            members: match detail {
                StackDetail::Members => Some(members.into_iter().cloned().collect()),
                StackDetail::Dependencies => None,
            },
        })
    }

    pub(super) fn changed_by(&self, update: &mut Update) {
        if update.told.brief_changed.is_empty() {
            return;
        }
        for (key, kept) in &self.0 {
            if kept.said.members.iter().any(|item| update.told.brief_changed.contains(item)) {
                update.changed.insert(key.clone());
            }
        }
    }

    pub(super) fn forget_unused(
        &mut self,
        used: &HashSet<&StackOf>,
        forgotten: &mut Vec<(Subject, Facet)>,
    ) -> HashSet<&Item> {
        self.0.retain(|key, _| {
            if used.contains(key) {
                return true;
            }
            forgotten.push((Subject::Stack(key.clone()), Facet::Membership));
            false
        });
        self.0.values().flat_map(|kept| &kept.said.members).collect()
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by_ms: i64) {
        for kept in self.0.values_mut() {
            kept.read_at_ms -= by_ms;
        }
    }
}

fn member<'a>(item: &Item, items: &'a HashMap<Item, Kept>) -> Option<&'a StackMember> {
    let member = items.get(item)?.brief()?;
    item.numbered(member.number).then_some(member)
}

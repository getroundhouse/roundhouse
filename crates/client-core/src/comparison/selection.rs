use std::collections::HashMap;

use protocol::comparison::DiffRange;
use protocol::model::{Observed, PullRequestNumber, StackMember};

use super::Base;
use crate::records::InWorkspace;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tip {
    Workspace,
    Single(PullRequestNumber),
    Range(PullRequestNumber),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Highlight {
    Outside,
    Included,
    Tip,
}

/// Positions run from the trunk (zero) up the stack. Keep both endpoints by identity across refreshes.
pub struct Selection {
    pub(super) branch: String,
    pub(super) default: Base,
    pub(super) root: Base,
    members: Vec<StackMember>,
    positions: HashMap<PullRequestNumber, usize>,
    checkout: usize,
    digits: usize,
    tip: Tip,
    pub(super) base: Base,
}

impl Selection {
    pub fn new(shown: &InWorkspace) -> Self {
        let records = shown.all();
        let workspace = shown.workspace();
        let default =
            Base::named(records.workspace_detail(&workspace.id).and_then(|d| d.base_ref.as_deref()).unwrap_or("HEAD"));
        let branch = records
            .workspace_branches(workspace)
            .and_then(|branches| branches.checked_out())
            .map_or(&workspace.branch, |b| &b.name)
            .to_string();
        let mut result = Self::workspace(branch, default);
        let (Observed::Current { value: Some(pr) } | Observed::AsOf { value: Some(pr), .. }) =
            records.workspace_pull_request(&workspace.id)
        else {
            return result;
        };
        let (Observed::Current { value } | Observed::AsOf { value, .. }) = pr.detail else { return result };
        if let Some(stack) = &value.stack
            && let Some(members) = &stack.members
        {
            result.with_stack(value.number, &format!("origin/{}", stack.destination), members);
        }
        result
    }

    pub(super) fn workspace(branch: String, default: Base) -> Self {
        Self {
            branch,
            root: default.clone(),
            base: default.clone(),
            default,
            members: Vec::new(),
            positions: HashMap::new(),
            checkout: 0,
            digits: 0,
            tip: Tip::Workspace,
        }
    }

    pub(super) fn with_stack(&mut self, checkout: PullRequestNumber, root: &str, members: &[StackMember]) {
        if members.len() < 2 {
            return;
        }
        let Some(index) = members.iter().position(|pr| pr.number == checkout) else { return };
        self.checkout = index + 1;
        self.root = Base::named(root);
        self.members = members.to_vec();
        self.positions = members.iter().enumerate().map(|(i, pr)| (pr.number, i + 1)).collect();
        self.digits = members.iter().map(|pr| pr.number.get().ilog10() as usize + 1).max().unwrap_or_default();
    }

    /// Return whether a gesture referring to the previous positions must be cancelled.
    pub fn synchronize(&mut self, mut next: Self) -> bool {
        let same = self.branch == next.branch && self.default == next.default;
        if same && (self.edits() || self.committed().is_some_and(|pr| next.positions.contains_key(&pr.number))) {
            next.tip = self.tip;
            if matches!(self.tip, Tip::Single(_)) {
                next.select(next.tip());
            } else if !next.set_base(self.base.clone()) {
                next.home();
            }
        }
        let cancel = !same || self.positions != next.positions || self.checkout != next.checkout;
        *self = next;
        cancel
    }

    pub fn home(&mut self) {
        self.tip = Tip::Workspace;
        self.base = self.default.clone();
    }

    pub fn stacked(&self) -> bool {
        !self.members.is_empty()
    }

    pub fn top(&self) -> usize {
        self.members.len()
    }

    pub fn digits(&self) -> usize {
        self.digits
    }

    pub fn checkout(&self) -> usize {
        self.checkout
    }

    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn base(&self) -> &Base {
        &self.base
    }

    pub fn workspace_base(&self) -> &Base {
        &self.default
    }

    pub fn edits(&self) -> bool {
        self.tip == Tip::Workspace
    }

    pub fn tip(&self) -> usize {
        match self.tip {
            Tip::Workspace => self.checkout,
            Tip::Single(number) | Tip::Range(number) => self.positions[&number],
        }
    }

    pub fn tip_label(&self) -> String {
        if self.edits() { "Workspace".to_owned() } else { self.at(self.tip()).label() }
    }

    pub fn committed(&self) -> Option<&StackMember> {
        if self.edits() { None } else { self.member(self.tip()) }
    }

    pub fn member(&self, n: usize) -> Option<&StackMember> {
        self.members.get(n.checked_sub(1)?)
    }

    pub fn at(&self, n: usize) -> Base {
        self.member(n).map_or_else(|| self.root.clone(), |pr| Base::Pr(pr.number))
    }

    pub fn base_position(&self) -> Option<usize> {
        if matches!(self.tip, Tip::Single(_)) {
            return Some(self.tip() - 1);
        }
        match &self.base {
            Base::Pr(number) => self.positions.get(number).copied(),
            Base::Ref(_) | Base::Commit => (self.base == self.root).then_some(0),
        }
    }

    pub fn set_base(&mut self, base: Base) -> bool {
        if let Base::Pr(number) = &base
            && self.positions.get(number).is_none_or(|n| *n >= self.tip())
        {
            return false;
        }
        if let Tip::Single(number) = self.tip {
            self.tip = Tip::Range(number);
        }
        self.base = base;
        true
    }

    pub fn select(&mut self, n: usize) {
        let Some(member) = self.member(n) else { return };
        let number = member.number;
        // After a squash or rebase the PR below may no longer name this PR's base.
        self.base = if self.member(n - 1).is_some_and(|previous| previous.head != member.base) {
            Base::Ref(member.base.to_string())
        } else {
            self.at(n - 1)
        };
        self.tip = Tip::Single(number);
    }

    /// The lower endpoint is excluded. Extending a workspace diff downwards keeps local edits.
    pub fn span(&mut self, a: usize, b: usize) {
        let tip = a.max(b);
        let Some(member) = self.member(tip) else { return };
        if tip != self.tip() || !self.edits() {
            if a == b {
                self.select(tip);
                return;
            }
            self.tip = Tip::Range(member.number);
        }
        self.base = self.at(if a == b { tip - 1 } else { a.min(b) });
    }

    pub fn default_range(&self) -> bool {
        self.tip() == self.checkout && self.base == self.default
    }

    pub fn highlight(&self, n: usize, preview: Option<usize>) -> Highlight {
        if preview.is_none() && self.default_range() {
            Highlight::Outside
        } else if n == self.tip() {
            Highlight::Tip
        } else if n < self.tip() && preview.or_else(|| self.base_position()).is_some_and(|base| n > base) {
            Highlight::Included
        } else {
            Highlight::Outside
        }
    }

    /// Only the live workspace against its usual base uses the watched changes.
    pub fn range(&self) -> Option<DiffRange> {
        if self.edits() && self.base == self.default {
            return None;
        }
        let tip = self.committed().map(|pr| pr.head.clone());
        let base = match &self.base {
            Base::Commit => "HEAD".to_owned(),
            Base::Pr(_) => self.member(self.base_position()?)?.head.to_string(),
            Base::Ref(_) if !self.edits() && self.base == self.root => self.members.first()?.base.to_string(),
            Base::Ref(name) => name.clone(),
        };
        Some(DiffRange { base, tip })
    }
}

use std::collections::{BTreeMap, BTreeSet};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    BranchName, CommitId, GitHubRepository, GithubRepositoryName, PrState, PullRequestNumber, PullRequestsSnapshot,
    Reference,
};
use serde_json::Value;

use super::asked::{PullRequestsAsk, Pulls, Unread};
use super::facets::{self, Checks, PullFacets, Rules};
use super::parse::{self, Metadata, Policy, ReportedCheck};
use super::query::Part;
use super::said::{changed, incomplete, next, not_there, string};
use super::stacks::{Memberships, Stacks};
use crate::references::pull_request_reference;

pub(super) struct Reading {
    pub(super) ask: PullRequestsAsk,
    began_ms: i64,
    repository: Option<GitHubRepository>,
    to_look: BTreeSet<PullRequestNumber>,
    looked: BTreeMap<PullRequestNumber, Looked>,
    branches: Vec<Branch>,
    /// Those above each, which a failure to read it fails too.
    dependents: BTreeMap<PullRequestNumber, BTreeSet<PullRequestNumber>>,
    summaries: Vec<(PullRequestNumber, Result<Reference, ApiError>)>,
    failed: Option<Unread>,
}

/// What's been read of one pull request.
struct Looked {
    revision: Option<CommitId>,
    metadata: Metadata,
    dependencies: Option<Vec<PullRequestNumber>>,
    checks: Vec<ReportedCheck>,
    checks_after: Option<String>,
    /// What it was when looked at again, once every other part of the read was in.
    confirmed: Option<PullFacets>,
}

struct Branch {
    name: String,
    policy: Policy,
    after: Option<String>,
    read: bool,
    known: bool,
}

impl Reading {
    pub(super) fn new(ask: PullRequestsAsk) -> Self {
        let to_look = ask.selection.numbers().iter().copied().collect();
        Self {
            ask,
            began_ms: jiff::Timestamp::now().as_millisecond(),
            repository: None,
            to_look,
            looked: BTreeMap::new(),
            branches: Vec::new(),
            dependents: BTreeMap::new(),
            summaries: Vec::new(),
            failed: None,
        }
    }

    /// Resolve the selection and its stacks before confirming any of them.
    pub(super) fn parts(&mut self, stacks: &Stacks) -> Vec<Part> {
        if self.failed.is_some() {
            return Vec::new();
        }
        let mut parts = Vec::new();
        for (&number, looked) in &mut self.looked {
            if let Some(after) = &looked.checks_after {
                parts.push(Part::Checks { number, after: after.clone() });
            }
            let Some(place) = &looked.metadata.place else { continue };
            let stack = match stacks.read(&place.id) {
                Err(error) => {
                    self.fail(error, Some(number));
                    return Vec::new();
                }
                Ok(None) => {
                    parts.extend(stacks.page(number, &place.id));
                    continue;
                }
                Ok(Some(stack)) => stack,
            };
            if looked.dependencies.is_some() {
                continue;
            }
            let dependencies = match stack.dependencies(&looked.metadata) {
                Ok(dependencies) => dependencies,
                Err(error) => {
                    self.fail(error, Some(number));
                    return Vec::new();
                }
            };
            if looked.metadata.state == PrState::Open && self.ask.expands(number) {
                for lower in &dependencies {
                    self.dependents.entry(*lower).or_default().insert(number);
                    self.to_look.insert(*lower);
                }
            }
            looked.dependencies = Some(dependencies);
        }
        self.to_look.retain(|number| !self.looked.contains_key(number));
        parts.extend(self.to_look.iter().copied().map(Part::Look));
        parts
    }

    pub(super) fn confirmations(&self, stacks: &Stacks) -> Vec<Part> {
        if self.failed.is_some() {
            return Vec::new();
        }
        let mut parts = Vec::new();
        for (index, branch) in self.branches.iter().enumerate().filter(|(_, branch)| !branch.read) {
            parts.push(Part::Branch { index, branch: branch.name.clone(), after: branch.after.clone() });
        }
        for (&number, looked) in &self.looked {
            if let Some(place) = &looked.metadata.place {
                parts.extend(stacks.page(number, &place.id));
            }
            if looked.confirmed.is_none() {
                let head = looked
                    .dependencies
                    .as_ref()
                    .filter(|lower| looked.metadata.state == PrState::Open && !lower.is_empty())
                    .map(|_| looked.metadata.head.as_str().to_owned());
                parts.push(Part::Confirm { number, head });
            }
        }
        parts
    }

    pub(super) fn take_repository(&mut self, repository: &Value) {
        if repository.is_null() {
            let message = "the repository isn't there, or the token the pull requests are read with can't see it";
            return self.fail(ApiError::new(ErrorCode::Unavailable, message), None);
        }
        match (string(repository, "url"), string(repository, "nameWithOwner")) {
            (Ok(url), Ok(name_with_owner)) => self.repository = Some(GitHubRepository { url, name_with_owner }),
            _ => self.fail(incomplete(), None),
        }
    }

    pub(super) fn take(&mut self, part: &Part, answered: &Value, stacks: &mut Stacks) {
        if self.failed.is_some() {
            return;
        }
        let taken = match part {
            Part::Look(number) => self.take_look(*number, answered),
            // A bad page affects every ask sharing this stack. Each sees that failure on its next round.
            Part::Stack { id, .. } => return stacks.take(id, answered),
            Part::Checks { number, .. } => self.take_checks_page(*number, answered),
            Part::Branch { index, .. } => self.take_branch(*index, answered),
            Part::Confirm { number, .. } => self.take_confirmed(*number, answered, stacks),
        };
        if let Err(error) = taken {
            self.fail(error, part.about());
        }
    }

    pub(super) fn fail(&mut self, error: ApiError, about: Option<PullRequestNumber>) {
        if self.failed.is_some() {
            return;
        }
        let mut affected = Vec::new();
        if let Some(number) = about {
            affected.push(number);
            let above = self.dependents.get(&number).into_iter().flatten();
            affected.extend(above.copied().filter(|above| *above != number));
        }
        self.failed = Some(Unread { error, about, affected });
    }

    fn take_look(&mut self, number: PullRequestNumber, pr: &Value) -> Result<(), ApiError> {
        self.to_look.remove(&number);
        if pr.is_null() {
            return Err(not_there(number));
        }
        let summary = self.summary(pr);
        self.summaries.push((number, summary));
        let metadata = Metadata::read(pr)?;
        if metadata.number != number {
            return Err(changed());
        }
        if metadata.state == PrState::Open && !self.branches.iter().any(|branch| branch.name == metadata.destination) {
            let name = metadata.destination.clone();
            let known = self.ask.known_rules.iter().find(|(branch, _)| branch.as_str() == name);
            self.branches.push(match known {
                Some((_, rules)) => Branch { name, policy: rules.clone(), after: None, read: true, known: true },
                None => Branch { name, policy: Policy::default(), after: None, read: false, known: false },
            });
        }
        let mut looked = Looked {
            revision: pr["statusCheckRollup"]["commit"]["oid"].as_str().map(Into::into),
            dependencies: metadata.place.is_none().then(Vec::new),
            metadata,
            checks: Vec::new(),
            checks_after: None,
            confirmed: None,
        };
        // Only an open one's checks can still matter.
        let rollup = &pr["statusCheckRollup"];
        if !rollup.is_null() && pr["state"] == "OPEN" {
            parse::checks(rollup, pr, &mut looked.checks)?;
            looked.checks_after = next(&rollup["contexts"])?;
        }
        self.looked.insert(number, looked);
        Ok(())
    }

    fn take_checks_page(&mut self, number: PullRequestNumber, pr: &Value) -> Result<(), ApiError> {
        let looked = self.looked.get_mut(&number).ok_or_else(incomplete)?;
        if string(pr, "headRefOid")? != looked.metadata.head.as_str() {
            return Err(changed());
        }
        let rollup = &pr["statusCheckRollup"];
        if rollup.is_null() {
            return Err(changed());
        }
        parse::checks(rollup, pr, &mut looked.checks)?;
        looked.checks_after = next(&rollup["contexts"])?;
        Ok(())
    }

    fn take_branch(&mut self, index: usize, reference: &Value) -> Result<(), ApiError> {
        let branch = self.branches.get_mut(index).ok_or_else(incomplete)?;
        let reference = Some(reference).filter(|reference| reference.is_object()).ok_or_else(incomplete)?;
        branch.policy.include(reference)?;
        branch.after = next(&reference["rules"])?;
        branch.read = branch.after.is_none();
        Ok(())
    }

    /// It has to be what it was when looked at first, in the same place in the same stack.
    fn take_confirmed(&mut self, number: PullRequestNumber, pr: &Value, stacks: &mut Stacks) -> Result<(), ApiError> {
        let summary = self.summary(pr);
        let looked = self.looked.get_mut(&number).ok_or_else(incomplete)?;
        if pr.is_null() || Metadata::read(pr)? != looked.metadata {
            return Err(changed());
        }
        let (_, kept) = self.summaries.iter_mut().find(|(n, _)| *n == number).ok_or_else(incomplete)?;
        *kept = summary;
        let Reference::PullRequest(pull) = kept.as_ref().map_err(Clone::clone)? else { return Err(incomplete()) };
        if let Some(place) = &looked.metadata.place {
            stacks.confirmed(place, pull);
        }
        let dependencies = std::mem::take(looked.dependencies.as_mut().ok_or_else(incomplete)?);
        looked.confirmed = Some(PullFacets {
            summary: pull.said().clone(),
            history: facets::history(pr)?,
            stack: facets::stack(pr, &looked.metadata, dependencies)?,
            membership: None,
            checks: Checks {
                head: looked.metadata.head.clone(),
                revision: looked.revision.take(),
                reported: std::mem::take(&mut looked.checks),
            },
        });
        Ok(())
    }

    fn summary(&self, pr: &Value) -> Result<Reference, ApiError> {
        let repository = self.repository.as_ref().ok_or_else(incomplete)?;
        let name = GithubRepositoryName::try_from(repository.name_with_owner.clone()).map_err(|_| incomplete())?;
        pull_request_reference(name, pr, self.began_ms)
    }

    pub(super) fn take_summaries(&mut self) -> Vec<(PullRequestNumber, Result<Reference, ApiError>)> {
        std::mem::take(&mut self.summaries)
    }

    pub(super) fn read_rules(&self) -> Vec<(BranchName, Rules)> {
        let read = self.branches.iter().filter(|branch| branch.read && !branch.known);
        read.map(|branch| (BranchName::from(branch.name.as_str()), branch.policy.clone())).collect()
    }

    pub(super) fn finish(
        self,
        memberships: &Memberships,
    ) -> Result<(Pulls, Vec<(PullRequestNumber, PullFacets)>), Unread> {
        if let Some(failed) = self.failed {
            return Err(failed);
        }
        let repository = self.repository.ok_or_else(|| Unread::whole(incomplete()))?;
        let name = GithubRepositoryName::try_from(repository.name_with_owner.clone())
            .map_err(|_| Unread::whole(incomplete()))?;
        let mut pull_requests = Vec::with_capacity(self.looked.len());
        let mut facets = Vec::with_capacity(self.looked.len());
        let mut stacks = BTreeMap::new();
        for (number, looked) in self.looked {
            let mut read = looked.confirmed.ok_or_else(|| Unread::whole(incomplete()))?;
            if let Some(place) = &looked.metadata.place
                && let Some(stack) = memberships.get(&place.id)
            {
                read.membership = Some(stack.clone());
                stacks.insert(number, stack.clone());
            }
            let rules = self
                .branches
                .iter()
                .find(|branch| read.summary.state == PrState::Open && branch.name == read.stack.destination.as_str())
                .map(|branch| &branch.policy);
            pull_requests.push(read.observe(name.clone(), number, rules, self.began_ms));
            facets.push((number, read));
        }
        let snapshot = PullRequestsSnapshot { repository, observed_at_ms: self.began_ms, pull_requests };
        Ok((Pulls { snapshot, stacks }, facets))
    }
}

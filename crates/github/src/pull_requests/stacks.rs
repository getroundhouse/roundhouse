//! A stack has one GitHub node ID however many of its pull requests were asked for. Page it once per read, then
//! confirm its order, states and commits once while confirming the individual pull requests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{CommitId, GithubStackId, PrState, PullRequest, PullRequestNumber, StackMember};
use serde_json::Value;

use super::parse::Metadata;
use super::query::Part;
use super::said::{array, changed, incomplete, next};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackMembership {
    pub id: GithubStackId,
    pub members: Vec<StackMember>,
}

pub(super) type Memberships = BTreeMap<GithubStackId, Arc<StackMembership>>;

/// Open pull requests below this one in stack order, lowest first.
pub fn open_below(
    number: PullRequestNumber,
    entries: impl Iterator<Item = (PullRequestNumber, Option<PrState>)>,
) -> Vec<PullRequestNumber> {
    entries
        .take_while(|(other, _)| *other != number)
        .filter_map(|(other, state)| (state == Some(PrState::Open)).then_some(other))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) id: GithubStackId,
    pub(super) position: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    number: PullRequestNumber,
    state: PrState,
    head: Option<CommitId>,
    base: Option<CommitId>,
}

impl Entry {
    fn read(pr: &Value) -> Result<Self, ApiError> {
        let number = pr["number"].as_u64().ok_or_else(incomplete)?;
        let state = match pr["state"].as_str() {
            Some("OPEN") => PrState::Open,
            Some("MERGED") => PrState::Merged,
            Some("CLOSED") => PrState::Closed,
            _ => return Err(incomplete()),
        };
        Ok(Self {
            number: PullRequestNumber::try_from(number).map_err(|_| incomplete())?,
            state,
            head: pr["headRefOid"].as_str().map(Into::into),
            base: pr["baseRefOid"].as_str().map(Into::into),
        })
    }

    fn member(&self, pr: &Value) -> Option<StackMember> {
        Some(StackMember {
            number: self.number,
            state: Some(self.state),
            title: pr["title"].as_str()?.to_owned(),
            url: pr["url"].as_str()?.to_owned(),
            head: self.head.clone()?,
            base: self.base.clone()?,
            rollup: pr["statusCheckRollup"]["state"].as_str().map(crate::references::checks),
        })
    }
}

#[derive(Default)]
pub(super) struct Stacks(BTreeMap<GithubStackId, Result<Pages, ApiError>>);

#[derive(Default)]
struct Pages {
    after: Option<String>,
    total: Option<u64>,
    entries: BTreeMap<u64, Entry>,
    members: BTreeMap<u64, StackMember>,
    numbers: BTreeSet<PullRequestNumber>,
    read: Option<Ordered>,
    confirmed: bool,
}

pub(super) struct Ordered {
    entries: BTreeMap<u64, Entry>,
}

impl Ordered {
    /// Check the individual read against the stack, even for a lower PR read in a later round.
    pub(super) fn dependencies(&self, metadata: &Metadata) -> Result<Vec<PullRequestNumber>, ApiError> {
        let place = metadata.place.as_ref().ok_or_else(incomplete)?;
        let entry = self.entries.get(&place.position).ok_or_else(changed)?;
        if entry.number != metadata.number
            || entry.state != metadata.state
            || entry.head.as_ref().is_some_and(|head| *head != metadata.head)
            || entry.base.as_ref().is_some_and(|base| *base != metadata.base)
        {
            return Err(changed());
        }
        // A missing display field can hide the stack without hiding its dependencies.
        Ok(open_below(metadata.number, self.entries.values().map(|entry| (entry.number, Some(entry.state)))))
    }
}

impl Stacks {
    /// The stack pages establish order and commits. Individual confirmations can see a later title or check result.
    pub(super) fn confirmed(&mut self, place: &Place, pr: &PullRequest) {
        let Some(Ok(pages)) = self.0.get_mut(&place.id) else { return };
        if let Some(member) = pages.members.get_mut(&place.position) {
            member.title.clone_from(&pr.said().about.title);
            member.url.clone_from(&pr.said().about.url);
            member.rollup = pr.said().rollup;
        }
    }

    /// Freeze each stack once after all asks have finished confirming their PRs.
    pub(super) fn memberships(self) -> Memberships {
        self.0
            .into_iter()
            .filter_map(|(id, pages)| {
                let pages = pages.ok()?;
                if !pages.confirmed || pages.read?.entries.len() != pages.members.len() {
                    return None;
                }
                let members = pages.members.into_values().collect();
                Some((id.clone(), Arc::new(StackMembership { id, members })))
            })
            .collect()
    }

    pub(super) fn read(&self, id: &GithubStackId) -> Result<Option<&Ordered>, ApiError> {
        match self.0.get(id) {
            Some(Ok(pages)) => Ok(pages.read.as_ref()),
            Some(Err(error)) => Err(error.clone()),
            None => Ok(None),
        }
    }

    pub(super) fn page(&self, number: PullRequestNumber, id: &GithubStackId) -> Option<Part> {
        let pages = self.0.get(id).and_then(|result| result.as_ref().ok());
        if pages.is_some_and(|pages| pages.confirmed) {
            return None;
        }
        let after = pages.and_then(|pages| pages.after.clone());
        let confirming = pages.is_some_and(|pages| pages.read.is_some());
        Some(Part::Stack { number, id: id.clone(), after, confirming })
    }

    pub(super) fn take(&mut self, id: &GithubStackId, pr: &Value) {
        let result = self.0.entry(id.clone()).or_insert_with(|| Ok(Pages::default()));
        if let Ok(pages) = result
            && let Err(error) = pages.include(id, &pr["stack"])
        {
            *result = Err(error);
        }
    }
}

impl Pages {
    fn include(&mut self, id: &GithubStackId, stack: &Value) -> Result<(), ApiError> {
        if stack["id"].as_str() != Some(id.as_str()) {
            return Err(changed());
        }
        let connection = &stack["entries"];
        let total = connection["totalCount"].as_u64().ok_or_else(incomplete)?;
        if *self.total.get_or_insert(total) != total {
            return Err(changed());
        }
        for node in array(connection, "nodes")? {
            let position = node["position"].as_u64().ok_or_else(incomplete)?;
            let pull = &node["pullRequest"];
            let entry = Entry::read(pull)?;
            if !self.numbers.insert(entry.number) || self.entries.contains_key(&position) {
                return Err(changed());
            }
            if self.read.is_none()
                && let Some(member) = entry.member(pull)
            {
                self.members.insert(position, member);
            }
            self.entries.insert(position, entry);
        }
        self.after = next(connection)?;
        if self.after.is_none() {
            self.finish(total)?;
        }
        Ok(())
    }

    fn finish(&mut self, total: u64) -> Result<(), ApiError> {
        let entries = std::mem::take(&mut self.entries);
        self.numbers.clear();
        if u64::try_from(entries.len()).ok() != Some(total) {
            return Err(changed());
        }
        if let Some(read) = &self.read {
            if read.entries != entries {
                return Err(changed());
            }
            self.confirmed = true;
        } else {
            self.read = Some(Ordered { entries });
        }
        Ok(())
    }
}

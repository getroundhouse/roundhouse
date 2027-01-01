//! The fields GitHub returns in a stack can arrive before or after the rest of a PR summary.
//! Access and freshness of a full read belong to the account that asked for it.
use std::collections::HashMap;

use protocol::model::{
    About, BranchName, GithubAccountId, GithubRepositoryName, Issue, MergeState, Mergeability, PullRequest, QueueState,
    Read, Reference, ReferenceLabel, ReferenceRead, Review, StackMember, Summary,
};
use serde::{Deserialize, Serialize};

use super::file::Row;
use super::keys::{Facet, Item, Subject};
use super::told::Update;

pub(crate) struct KeptSummary {
    pub(crate) found: Option<Reference>,
    pub(crate) read_at_ms: i64,
    /// Whether the read after that failed, so it's what was known before.
    pub(crate) failed_since: bool,
}

#[derive(Serialize, Deserialize)]
enum Said {
    Issue(Box<Issue>),
    Pull(Box<FullFields>),
    Unknown,
    Missing,
}

/// Only the fields a stack query leaves out. A stack read must never make these appear fresh.
#[derive(Serialize, Deserialize)]
struct FullFields {
    repository: GithubRepositoryName,
    read_at_ms: i64,
    author: Option<String>,
    opened_at_ms: i64,
    comments: u32,
    labels: Vec<ReferenceLabel>,
    body: String,
    is_draft: bool,
    review: Review,
    queue: Option<QueueState>,
    merge_state: MergeState,
    mergeable: Mergeability,
    base_branch: BranchName,
    added: u32,
    removed: u32,
}

impl FullFields {
    fn split(pr: PullRequest) -> (StackMember, Self) {
        let Summary {
            about,
            state,
            is_draft,
            review,
            queue,
            merge_state,
            mergeable,
            base_branch,
            head,
            base,
            added,
            removed,
            rollup,
        } = pr.summary.said;
        let About { url, title, author, opened_at_ms, comments, labels, body } = about;
        let brief = StackMember { number: pr.number, title, url, head, base, rollup, state: Some(state) };
        let fields = Self {
            repository: pr.repository,
            read_at_ms: pr.summary.read_at_ms,
            author,
            opened_at_ms,
            comments,
            labels,
            body,
            is_draft,
            review,
            queue,
            merge_state,
            mergeable,
            base_branch,
            added,
            removed,
        };
        (brief, fields)
    }

    fn pull(&self, brief: &StackMember) -> Option<github::PullRead> {
        let about = About {
            url: brief.url.clone(),
            title: brief.title.clone(),
            author: self.author.clone(),
            opened_at_ms: self.opened_at_ms,
            comments: self.comments,
            labels: self.labels.clone(),
            body: self.body.clone(),
        };
        let said = Summary {
            about,
            state: brief.state?,
            is_draft: self.is_draft,
            review: self.review,
            queue: self.queue,
            merge_state: self.merge_state,
            mergeable: self.mergeable,
            base_branch: self.base_branch.clone(),
            head: brief.head.clone(),
            base: brief.base.clone(),
            added: self.added,
            removed: self.removed,
            rollup: brief.rollup,
        };
        Some(github::PullRead::new(self.repository.clone(), brief.number, Read { said, read_at_ms: self.read_at_ms }))
    }
}

#[derive(Default)]
pub(super) struct Kept {
    pub(super) asked_at_ms: Option<i64>,
    brief: Option<Read<StackMember>>,
    said: Option<Said>,
    said_at_ms: i64,
    by: Option<GithubAccountId>,
    access: HashMap<GithubAccountId, Attempt>,
}

#[derive(Default)]
struct Attempt {
    read_at_ms: i64,
    visibility: Option<Visibility>,
    failure: Option<String>,
}

enum Visibility {
    Found,
    Missing,
}

impl Kept {
    /// A new hub checks access on the first ask by each account.
    pub(super) fn load(&mut self, row: &Row) {
        match row.facet {
            Facet::Summary => {
                self.said = serde_json::from_str(&row.said).ok();
                self.said_at_ms = row.read_at_ms;
                self.asked_at_ms = Some(row.read_at_ms);
            }
            Facet::Brief => {
                self.brief = serde_json::from_str(&row.said).ok().map(|said| Read { said, read_at_ms: row.read_at_ms });
            }
            Facet::Rules | Facet::History | Facet::Stack | Facet::Membership | Facet::Checks => {}
        }
    }

    pub(super) fn read_at(&self, account: &GithubAccountId) -> Option<i64> {
        self.access.get(account).map(|attempt| attempt.read_at_ms)
    }

    pub(super) fn record(
        &mut self,
        item: &Item,
        account: Option<&GithubAccountId>,
        result: Result<Option<Reference>, String>,
        read_at_ms: i64,
        update: &mut Update,
    ) {
        if let Some(id) = account {
            let attempt = self.access.entry(id.clone()).or_default();
            if attempt.read_at_ms > read_at_ms {
                return;
            }
            attempt.read_at_ms = read_at_ms;
            match &result {
                Ok(found) => {
                    attempt.failure = None;
                    attempt.visibility = Some(if found.is_some() { Visibility::Found } else { Visibility::Missing });
                }
                Err(why) => {
                    attempt.failure = Some(why.clone());
                    return;
                }
            }
        }
        let Ok(found) = result else { return };
        // A 404 can mean the reader lacks permission. A successful read from another account still applies.
        let older = self.said_at_ms > read_at_ms;
        match &self.said {
            Some(Said::Missing) if found.is_none() && older => return,
            Some(Said::Issue(_) | Said::Pull(_) | Said::Unknown) if found.is_none() || older => return,
            _ => {}
        }
        let said = match found {
            Some(Reference::PullRequest(pr)) => {
                let (brief, fields) = FullFields::split(pr);
                // A full read needs both rows after reopening. Its compact fields must last at least as long as
                // the summary, even when the response carries an earlier timestamp than the cache read.
                self.record_brief(item, brief, fields.read_at_ms.max(read_at_ms), update);
                Said::Pull(Box::new(fields))
            }
            Some(Reference::Issue(issue)) => Said::Issue(Box::new(issue)),
            Some(Reference::Unknown) => Said::Unknown,
            None => Said::Missing,
        };
        self.by = account.cloned();
        self.said_at_ms = read_at_ms;
        update.rows.extend(Row::new(Subject::Item(item.clone()), Facet::Summary, &said, read_at_ms));
        self.said = Some(said);
    }

    pub(super) fn record_member(&mut self, item: &Item, member: &StackMember, read_at_ms: i64, update: &mut Update) {
        // The individual PR is confirmed after the stack page in the same read.
        if self.brief.as_ref().is_none_or(|kept| kept.read_at_ms < read_at_ms) {
            self.record_brief(item, member.clone(), read_at_ms, update);
        }
    }

    fn record_brief(&mut self, item: &Item, brief: StackMember, read_at_ms: i64, update: &mut Update) {
        if let Some(kept) = &self.brief {
            if kept.read_at_ms > read_at_ms || (kept.read_at_ms == read_at_ms && kept.said == brief) {
                return;
            }
            if kept.said != brief {
                update.told.brief_changed.insert(item.clone());
            }
        }
        update.rows.extend(Row::new(Subject::Item(item.clone()), Facet::Brief, &brief, read_at_ms));
        self.brief = Some(Read { said: brief, read_at_ms });
    }

    pub(super) fn brief(&self) -> Option<&StackMember> {
        self.brief.as_ref().map(|read| &read.said)
    }

    pub(super) fn forget_summary(&mut self) {
        *self = Self { brief: self.brief.take(), ..Self::default() };
    }

    pub(super) fn read_by(&self, account: Option<&GithubAccountId>) -> bool {
        self.by.as_ref() == account
    }

    /// A compact member alone leaves the workspace PR unread.
    pub(super) fn linked(&mut self, url: &str, now_ms: i64) -> Option<&StackMember> {
        let Said::Pull(_) = self.said.as_ref()? else { return None };
        let member = &self.brief.as_ref()?.said;
        if member.url != url || member.state.is_none() {
            return None;
        }
        self.asked_at_ms = Some(now_ms);
        Some(member)
    }

    pub(super) fn pull(&self) -> Option<github::PullRead> {
        let Said::Pull(fields) = self.said.as_ref()? else { return None };
        fields.pull(self.brief()?)
    }

    fn found(&self) -> Option<Reference> {
        match self.said.as_ref()? {
            Said::Issue(issue) => Some(Reference::Issue(*issue.clone())),
            Said::Pull(_) => Some(Reference::PullRequest(self.pull()?.observe(None))),
            Said::Unknown => Some(Reference::Unknown),
            Said::Missing => None,
        }
    }

    pub(super) fn summary(&self) -> Option<KeptSummary> {
        let found = match self.said.as_ref()? {
            Said::Missing => None,
            Said::Issue(_) | Said::Pull(_) | Said::Unknown => Some(self.found()?),
        };
        let source = self.by.as_ref().and_then(|by| self.access.get(by));
        let failed_since = source.is_some_and(|a| {
            a.failure.is_some() || (matches!(a.visibility, Some(Visibility::Missing)) && found.is_some())
        });
        Some(KeptSummary { found, read_at_ms: self.said_at_ms, failed_since })
    }

    pub(super) fn answer(&self, account: &GithubAccountId) -> Option<ReferenceRead> {
        let attempt = self.access.get(account)?;
        Some(match attempt.visibility {
            Some(Visibility::Found) => ReferenceRead::Found { reference: Box::new(self.found()?) },
            Some(Visibility::Missing) => ReferenceRead::Missing,
            None => ReferenceRead::Unread { message: attempt.failure.clone()? },
        })
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by: i64) {
        self.said_at_ms -= by;
        self.asked_at_ms = self.asked_at_ms.map(|at| at - by);
        for attempt in self.access.values_mut() {
            attempt.read_at_ms -= by;
        }
        if let Some(brief) = &mut self.brief {
            brief.read_at_ms -= by;
        }
        match &mut self.said {
            Some(Said::Issue(issue)) => issue.summary.read_at_ms -= by,
            Some(Said::Pull(pr)) => pr.read_at_ms -= by,
            _ => {}
        }
    }
}

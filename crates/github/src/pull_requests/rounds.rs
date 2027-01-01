//! Reads many asks at once in rounds, each asking for what every ask needs next in as few queries as GitHub allows.

use std::collections::BTreeSet;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::GithubToken;
use serde_json::Value;

use super::asked::{FacetsRead, PullRequestsAsk, PullRequestsRead, RulesRead, SummaryRead, Unread};
use super::graphql::NoAnswer;
use super::query::{self, Asked, Part};
use super::reading::Reading;
use super::said::{RateLimit, failed, failed_about, incomplete, usage};
use super::stacks::Stacks;
use crate::Github;

/// Each part can ask for up to a hundred checks or stack entries. GitHub counts a query's points and time by how
/// much it could bring, so fifty keep a query to a few points and well inside GitHub's ten seconds.
pub(super) const PARTS_A_QUERY: usize = 50;

/// All told. Most asks are read in two queries a second or so apart, so one that moves twice in a row is moving all the
/// time.
const ATTEMPTS: u32 = 3;

/// Only a GitHub that pages for ever would reach it.
const ROUNDS_AT_MOST: u32 = 30;

/// For agents and the person, whose own `gh` shares the limit.
const KEPT_FOR_OTHERS_PERCENT: u32 = 20;

/// A read stops asking once what's left of GitHub's limit for the token is down to this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    ForOthers,
    /// For a read the person is waiting on.
    Nothing,
}

impl Leaving {
    pub fn kept(self, limit: &RateLimit) -> u32 {
        match self {
            Self::ForOthers => limit.limit.saturating_mul(KEPT_FOR_OTHERS_PERCENT) / 100,
            Self::Nothing => 0,
        }
    }

    pub fn stops_at(self, limit: Option<RateLimit>) -> Option<ApiError> {
        let limit = limit?;
        (limit.remaining <= self.kept(&limit)).then(|| {
            ApiError::new(
                ErrorCode::Worker,
                "GitHub's limit for reading pull requests is nearly used up until it resets",
            )
        })
    }
}

impl Github {
    /// Each ask gets its own answer, so one that fails, such as for a pull request that isn't there, fails no other.
    pub async fn read_pull_requests(
        &self,
        token: &GithubToken,
        asks: Vec<PullRequestsAsk>,
        leaving: Leaving,
    ) -> PullRequestsRead {
        let mut spent = Spent::new(leaving);
        let mut answers: Vec<Option<Result<_, Unread>>> = asks.iter().map(|_| None).collect();
        let (mut summaries, mut rules, mut facets) = (Vec::new(), Vec::new(), Vec::new());
        let mut reading: Vec<(usize, Reading)> = asks.iter().cloned().map(Reading::new).enumerate().collect();
        for attempt in 1..=ATTEMPTS {
            let mut stacks = Stacks::default();
            self.read_rounds(token, &mut reading, &mut spent, &mut stacks).await;
            let memberships = stacks.memberships();
            for (index, mut read) in std::mem::take(&mut reading) {
                let read_summaries = read.take_summaries();
                let read_rules = read.read_rules();
                match read.finish(&memberships) {
                    Err(unread) if unread.error.code == ErrorCode::Conflict && attempt < ATTEMPTS => {
                        reading.push((index, Reading::new(asks[index].clone())));
                    }
                    answer => {
                        let repository = &asks[index].repository;
                        let answer = answer.map(|(pulls, read)| {
                            let read_at_ms = pulls.snapshot.observed_at_ms;
                            facets.extend(read.into_iter().map(|(number, read)| FacetsRead {
                                repository: repository.clone(),
                                number,
                                facets: read,
                                read_at_ms,
                            }));
                            pulls
                        });
                        summaries.extend(read_summaries.into_iter().map(|(number, summary)| SummaryRead {
                            repository: repository.clone(),
                            number,
                            summary,
                        }));
                        rules.extend(read_rules.into_iter().map(|(branch, read)| RulesRead {
                            repository: repository.clone(),
                            branch,
                            rules: read,
                        }));
                        answers[index] = Some(answer);
                    }
                }
            }
            if reading.is_empty() {
                break;
            }
        }
        let unanswered = || Err(Unread::whole(incomplete()));
        let answers = answers.into_iter().map(|answer| answer.unwrap_or_else(unanswered)).collect();
        PullRequestsRead { answers, summaries, rules, facets, rate_limit: spent.rate_limit, refused: spent.refused }
    }

    async fn read_rounds(
        &self,
        token: &GithubToken,
        reading: &mut [(usize, Reading)],
        spent: &mut Spent,
        stacks: &mut Stacks,
    ) {
        for _ in 0..ROUNDS_AT_MOST {
            let batches = batches(wanted(reading, stacks));
            if batches.is_empty() {
                return;
            }
            for batch in batches {
                match self.spend(token, &written(reading, &batch), spent).await {
                    Ok(answer) => take(&answer, &batch, reading, stacks),
                    Err(error) => {
                        for (at, _) in &batch {
                            reading[*at].1.fail(error.clone(), None);
                        }
                    }
                }
            }
        }
        for (_, read) in reading.iter_mut() {
            read.fail(incomplete(), None);
        }
    }
}

/// All asks sharing a stack use the same pages, including the last check for changes.
fn wanted(reading: &mut [(usize, Reading)], stacks: &Stacks) -> Vec<(usize, Vec<Part>)> {
    let mut parts: Vec<_> = reading.iter_mut().map(|(_, read)| read.parts(stacks)).collect();
    if parts.iter().all(Vec::is_empty) {
        parts = reading.iter().map(|(_, read)| read.confirmations(stacks)).collect();
    }
    let mut requested = BTreeSet::new();
    for ask in &mut parts {
        ask.retain(|part| {
            let Part::Stack { id, .. } = part else { return true };
            requested.insert(id.clone())
        });
    }
    parts.into_iter().enumerate().filter(|(_, parts)| !parts.is_empty()).collect()
}

fn written(reading: &[(usize, Reading)], batch: &[(usize, Vec<Part>)]) -> String {
    let asked: Vec<Asked<'_>> = batch
        .iter()
        .map(|(at, parts)| Asked { index: *at, repository: &reading[*at].1.ask.repository, parts: parts.clone() })
        .collect();
    query::query(&asked)
}

/// An ask's parts are split between batches where they don't fit.
pub(super) fn batches(wanted: Vec<(usize, Vec<Part>)>) -> Vec<Vec<(usize, Vec<Part>)>> {
    let mut batches: Vec<Vec<(usize, Vec<Part>)>> = Vec::new();
    let mut batch: Vec<(usize, Vec<Part>)> = Vec::new();
    let mut room = PARTS_A_QUERY;
    for (at, parts) in wanted {
        for part in parts {
            if room == 0 {
                batches.push(std::mem::take(&mut batch));
                room = PARTS_A_QUERY;
            }
            match batch.last_mut() {
                Some((last, parts)) if *last == at => parts.push(part),
                _ => batch.push((at, vec![part])),
            }
            room -= 1;
        }
    }
    if !batch.is_empty() {
        batches.push(batch);
    }
    batches
}

/// An error whose path names no ask's part, such as one about the query itself, fails them all.
fn take(answer: &Value, batch: &[(usize, Vec<Part>)], reading: &mut [(usize, Reading)], stacks: &mut Stacks) {
    for error in answer["errors"].as_array().into_iter().flatten() {
        let path: Vec<&str> = error["path"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let asked = path.first().and_then(|alias| alias.strip_prefix('r')).and_then(|at| at.parse::<usize>().ok());
        match asked.and_then(|at| batch.iter().find(|(asked, _)| *asked == at)) {
            Some((at, parts)) => {
                let part = path.get(1).and_then(|alias| parts.iter().find(|part| part.alias() == *alias));
                let about = part.and_then(Part::about);
                reading[*at].1.fail(failed_about(error, about), about);
            }
            None => batch.iter().for_each(|(at, _)| reading[*at].1.fail(failed(error), None)),
        }
    }
    for (at, parts) in batch {
        let repository = &answer["data"][format!("r{at}")];
        let read = &mut reading[*at].1;
        read.take_repository(repository);
        for part in parts {
            read.take(part, &repository[part.alias()], stacks);
        }
    }
}

pub(crate) struct Spent {
    pub(crate) rate_limit: Option<RateLimit>,
    pub(crate) refused: bool,
    leaving: Leaving,
}

impl Github {
    /// Asks `query`, and counts what it took in `spent`. It isn't asked once what's left of GitHub's limit is down to
    /// what `spent` leaves.
    pub(crate) async fn spend(&self, token: &GithubToken, query: &str, spent: &mut Spent) -> Result<Value, ApiError> {
        if let Some(exhausted) = spent.exhausted() {
            return Err(exhausted);
        }
        let answered = self.graphql(token, query).await;
        spent.took(answered.as_ref().ok());
        spent.refused |= matches!(answered, Err(NoAnswer::Refused));
        answered.map_err(|no| no.error())
    }
}

impl Spent {
    pub(crate) fn new(leaving: Leaving) -> Self {
        Self { rate_limit: None, refused: false, leaving }
    }

    fn exhausted(&self) -> Option<ApiError> {
        self.leaving.stops_at(self.rate_limit)
    }

    fn took(&mut self, answer: Option<&Value>) {
        if let Some(limit) = answer.and_then(usage) {
            self.rate_limit = Some(limit);
        }
    }
}

use std::collections::HashSet;

use protocol::model::{GithubRepositoryName, IssueNumber};

use crate::pull_requests::named;

/// Each asks for up to [`LABELS`] labels and one commit, so a query costs a point or so.
pub(super) const ASKS_A_QUERY: usize = 50;

/// More than a chip or a card shows.
const LABELS: usize = 20;

const SHARED: &str = "number url title state createdAt author { login } comments { totalCount } bodyText";

pub(super) type Grouped<'a> = Vec<(&'a GithubRepositoryName, Vec<IssueNumber>)>;

/// Each asked once however many times it's asked, and grouped by repository in the order each was first asked.
pub(super) fn grouped(asks: &[(GithubRepositoryName, IssueNumber)]) -> Vec<Grouped<'_>> {
    let mut seen = HashSet::new();
    let distinct: Vec<(&GithubRepositoryName, IssueNumber)> =
        asks.iter().map(|(repository, number)| (repository, *number)).filter(|ask| seen.insert(*ask)).collect();
    distinct
        .chunks(ASKS_A_QUERY)
        .map(|chunk| {
            let mut grouped: Grouped<'_> = Vec::new();
            for &(repository, number) in chunk {
                match grouped.iter_mut().find(|(asked, _)| *asked == repository) {
                    Some((_, numbers)) => numbers.push(number),
                    None => grouped.push((repository, vec![number])),
                }
            }
            grouped
        })
        .collect()
}

pub(super) fn query(grouped: &Grouped<'_>) -> String {
    let repositories: Vec<String> = grouped
        .iter()
        .enumerate()
        .map(|(at, (repository, numbers))| {
            let asked: Vec<String> = numbers.iter().map(|number| asked(*number)).collect();
            format!("{}: repository({}) {{ nameWithOwner {} }}", alias(at), named(repository), asked.join(" "))
        })
        .collect();
    format!("query {{ {} rateLimit {{ limit remaining resetAt }} }}", repositories.join(" "))
}

pub(super) fn alias(at: usize) -> String {
    format!("r{at}")
}

pub(super) fn number_alias(number: IssueNumber) -> String {
    format!("n{number}")
}

/// GitHub numbers issues and pull requests together.
fn asked(number: IssueNumber) -> String {
    format!(
        "{}: issueOrPullRequest(number:{number}) {{ __typename ... on Issue {{ {SHARED} {} stateReason }} \
         ... on PullRequest {{ {} }} }}",
        number_alias(number),
        labels(),
        pull_request_summary(),
    )
}

pub(crate) fn pull_request_summary() -> String {
    format!(
        "{SHARED} {} isDraft additions deletions reviewDecision mergeQueueEntry {{ state }} mergeStateStatus \
         mergeable baseRefName baseRefOid headRefOid \
         commits(last:1) {{ nodes {{ commit {{ statusCheckRollup {{ state }} }} }} }}",
        labels()
    )
}

fn labels() -> String {
    format!("labels(first:{LABELS}) {{ nodes {{ name color }} }}")
}

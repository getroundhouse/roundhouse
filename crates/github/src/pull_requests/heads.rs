//! Finds a workspace's pull requests by the branch on GitHub its worktree pushes to, since local branch names repeat
//! across machines. Each branch is asked after twice in one query: by the branch itself, which gives its own pull
//! requests whatever they merge into, and by its name, for once GitHub has deleted it. By name also finds other forks'
//! branches of the same name, which can crowd out its pull requests.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{BranchName, CommitId, GithubRepositoryName, GithubToken, PrState, PullRequestNumber};
use serde_json::Value;

use super::query::{named, quote};
use super::rounds::{Leaving, Spent};
use super::said::RateLimit;
use super::said::{failed, incomplete};
use crate::Github;

/// Each asks for two lists of at most [`NEWEST`], so a query costs a point or two.
pub const BRANCHES_A_QUERY: usize = 50;

/// A branch has more than one when another pull request opens from it, or its name is used again once it's gone. Past
/// this, the oldest are left out.
const NEWEST: usize = 5;

/// `from` is `repository`, the one cloned, unless the branch is pushed to a fork. Once the branch is gone, only pull
/// requests into `repository` are found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadsAsk {
    pub repository: GithubRepositoryName,
    pub from: GithubRepositoryName,
    pub branch: BranchName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headed {
    /// Can differ from the ask's `repository`, as for a fork's pull request into the one it was forked from.
    pub into: GithubRepositoryName,
    pub number: PullRequestNumber,
    pub url: String,
    pub state: PrState,
    pub head: CommitId,
}

/// `answers` is in the order asked, and each newest first.
#[derive(Debug)]
pub struct HeadsRead {
    pub answers: Vec<Result<Vec<Headed>, HeadsUnread>>,
    pub rate_limit: Option<RateLimit>,
    pub refused: bool,
}

/// `Unseen` is GitHub showing the token no repository of that name: there's none, or the token's account can't see it,
/// or its organization keeps out the token's OAuth App. Reading again won't change that until someone acts on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadsUnread {
    Unseen { said: String },
    Failed(ApiError),
}

impl HeadsUnread {
    pub fn error(&self) -> ApiError {
        match self {
            Self::Unseen { said } => ApiError::new(ErrorCode::Unavailable, format!("GitHub couldn't be read: {said}")),
            Self::Failed(error) => error.clone(),
        }
    }
}

impl Github {
    /// Each ask gets its own answer, so one GitHub has nothing for fails no other.
    pub async fn read_heads(&self, token: &GithubToken, asks: &[HeadsAsk], leaving: Leaving) -> HeadsRead {
        let mut spent = Spent::new(leaving);
        let mut answers = Vec::with_capacity(asks.len());
        for (batch, first) in asks.chunks(BRANCHES_A_QUERY).zip((0..).step_by(BRANCHES_A_QUERY)) {
            match self.spend(token, &query(batch, first), &mut spent).await {
                Ok(answer) => answers.extend(taken(&answer, batch, first)),
                Err(error) => answers.extend(batch.iter().map(|_| Err(HeadsUnread::Failed(error.clone())))),
            }
        }
        HeadsRead { answers, rate_limit: spent.rate_limit, refused: spent.refused }
    }
}

/// Aliases `r` and the ask's number for the branch itself, and `n` and the number for its name.
fn query(batch: &[HeadsAsk], first: usize) -> String {
    let fields =
        "nodes { number url state headRefOid headRepository { nameWithOwner } baseRepository { nameWithOwner } }";
    let newest = format!("first:{NEWEST},orderBy:{{field:CREATED_AT,direction:DESC}}");
    let asked: Vec<String> = batch
        .iter()
        .zip(first..)
        .map(|(ask, at)| {
            let branch = quote(&format!("refs/heads/{}", ask.branch.as_str()));
            format!(
                "r{at}: repository({}) {{ h: ref(qualifiedName:{branch}) {{ associatedPullRequests({newest}) {{ \
                 {fields} }} }} }} n{at}: repository({}) {{ h: pullRequests(headRefName:{},{newest}) {{ {fields} }} }}",
                named(&ask.from),
                named(&ask.repository),
                quote(ask.branch.as_str()),
            )
        })
        .collect();
    format!("query {{ {} rateLimit {{ limit remaining resetAt }} }}", asked.join(" "))
}

/// An error about the branch itself, as for a fork deleted since, leaves what its name finds. One about those by name
/// fails the ask, and one naming no ask fails them all.
fn taken(answer: &Value, batch: &[HeadsAsk], first: usize) -> Vec<Result<Vec<Headed>, HeadsUnread>> {
    let mut errors: Vec<Errors> = batch.iter().map(|_| Errors::default()).collect();
    for error in answer["errors"].as_array().into_iter().flatten() {
        let alias = error["path"].as_array().and_then(|path| path.first()).and_then(Value::as_str);
        let side = alias.and_then(|alias| alias.chars().next());
        let at = alias.and_then(|alias| alias.strip_prefix(['r', 'n'])).and_then(|at| at.parse::<usize>().ok());
        match at.and_then(|at| at.checked_sub(first)).filter(|at| *at < batch.len()) {
            Some(at) if side == Some('r') => errors[at].branch = Some(failed(error)),
            Some(at) => errors[at].by_name = Some(unread(error)),
            None => return batch.iter().map(|_| Err(HeadsUnread::Failed(failed(error)))).collect(),
        }
    }
    batch
        .iter()
        .zip(first..)
        .zip(errors)
        .map(|((ask, at), errors)| {
            let branch = &answer["data"][format!("r{at}")]["h"];
            match (errors, branch.is_object()) {
                (Errors { branch: None, .. }, true) => of_branch(branch).map_err(HeadsUnread::Failed),
                (Errors { by_name: Some(error), .. }, _) => Err(error),
                (Errors { by_name: None, .. }, _) => {
                    by_name(&answer["data"][format!("n{at}")]["h"], ask).map_err(HeadsUnread::Failed)
                }
            }
        })
        .collect()
}

#[derive(Default)]
struct Errors {
    branch: Option<ApiError>,
    by_name: Option<HeadsUnread>,
}

fn unread(error: &Value) -> HeadsUnread {
    let of_the_repository = error["path"].as_array().is_some_and(|path| path.len() == 1);
    match error["type"].as_str() {
        Some("NOT_FOUND" | "FORBIDDEN") if of_the_repository => {
            let said = error["message"].as_str().unwrap_or("GitHub said nothing more");
            HeadsUnread::Unseen { said: said.to_string() }
        }
        _ => HeadsUnread::Failed(failed(error)),
    }
}

fn of_branch(branch: &Value) -> Result<Vec<Headed>, ApiError> {
    let nodes = branch["associatedPullRequests"]["nodes"].as_array().ok_or_else(incomplete)?;
    nodes
        .iter()
        .map(|node| {
            let into = node["baseRepository"]["nameWithOwner"].as_str().map(str::to_string);
            let into = into.and_then(|into| GithubRepositoryName::try_from(into).ok()).ok_or_else(incomplete)?;
            headed(node, into)
        })
        .collect()
}

/// Those of `found`'s pull requests headed in `ask.from`. One whose head repository is gone, as a fork deleted since,
/// can't be the branch's.
fn by_name(found: &Value, ask: &HeadsAsk) -> Result<Vec<Headed>, ApiError> {
    let nodes = found["nodes"].as_array().ok_or_else(incomplete)?;
    let from = |node: &Value| node["headRepository"]["nameWithOwner"].as_str().map(str::to_string);
    nodes
        .iter()
        .filter(|node| from(node).is_some_and(|from| from.eq_ignore_ascii_case(ask.from.as_str())))
        .map(|node| headed(node, ask.repository.clone()))
        .collect()
}

fn headed(node: &Value, into: GithubRepositoryName) -> Result<Headed, ApiError> {
    let number = node["number"].as_u64().and_then(|n| PullRequestNumber::try_from(n).ok()).ok_or_else(incomplete)?;
    let url = node["url"].as_str().map(str::to_string).ok_or_else(incomplete)?;
    let state = serde_json::from_value(node["state"].clone()).unwrap_or(PrState::Unknown);
    let head = node["headRefOid"].as_str().map(CommitId::from).ok_or_else(incomplete)?;
    Ok(Headed { into, number, url, state, head })
}

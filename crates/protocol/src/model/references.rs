use serde::{Deserialize, Serialize};

use super::{GithubRepositoryName, PullRequest, Read};

/// Issues and pull requests are counted together, from 1 to GraphQL's largest whole number.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64")]
pub struct IssueNumber(#[cbor(decode_with = "validated")] u64);

fn validated<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<u64, rrpc::minicbor::decode::Error> {
    IssueNumber::try_from(decoder.u64()?).map(IssueNumber::get).map_err(rrpc::minicbor::decode::Error::message)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("an issue's or a pull request's number is between 1 and 2147483647")]
pub struct IssueNumberError;

impl IssueNumber {
    pub fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for IssueNumber {
    type Error = IssueNumberError;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        let largest = u64::try_from(i32::MAX).map_err(|_| IssueNumberError)?;
        if value == 0 || value > largest {
            return Err(IssueNumberError);
        }
        Ok(Self(value))
    }
}

impl std::fmt::Display for IssueNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReferenceAsk {
    pub repository: GithubRepositoryName,
    pub number: IssueNumber,
}

impl ReferenceAsk {
    /// Issues and pull requests share a number space on github.com.
    pub fn github_url(url: &str) -> Option<Self> {
        let path = url.strip_prefix("https://github.com/").or_else(|| url.strip_prefix("http://github.com/"))?;
        Self::github_path(path, &["issues", "pull"])
    }

    /// Only an HTTPS issue link can supply a headline for a title.
    pub fn github_issue_url(url: &str) -> Option<Self> {
        Self::github_path(url.strip_prefix("https://github.com/")?, &["issues"])
    }

    fn github_path(path: &str, kinds: &[&str]) -> Option<Self> {
        let mut parts = path.split(['#', '?']).next()?.trim_end_matches('/').split('/');
        let (owner, name, kind, number) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || !kinds.contains(&kind) {
            return None;
        }
        let number = IssueNumber::try_from(number.parse::<u64>().ok()?).ok()?;
        Some(Self { repository: GithubRepositoryName::new(owner, name).ok()?, number })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "a chip names issues as often as pull requests, each kept once, and a read sends it boxed"
)]
pub enum Reference {
    Issue(Issue),
    PullRequest(PullRequest),
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// As GitHub names it, which can differ in case from how it was asked for.
    pub repository: GithubRepositoryName,
    pub number: IssueNumber,
    pub summary: Read<IssueSummary>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IssueSummary {
    pub about: About,
    pub state: IssueState,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct About {
    #[n(1)]
    pub url: String,
    #[n(2)]
    pub title: String,
    /// `None` for an account that's gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub author: Option<String>,
    #[n(4)]
    pub opened_at_ms: i64,
    #[n(5)]
    pub comments: u32,
    #[serde(default)]
    #[n(6)]
    pub labels: Vec<ReferenceLabel>,
    /// The start, as plain text, cut at [`REFERENCE_BODY_CHARS`].
    #[serde(default)]
    #[n(7)]
    pub body: String,
}

/// More than a card shows, so each client can cut it where it fits.
pub const REFERENCE_BODY_CHARS: usize = 400;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IssueState {
    Open,
    /// Closed as done.
    Done,
    /// Closed as not planned, or as a duplicate.
    NotPlanned,
    #[serde(other)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReferenceLabel {
    #[n(1)]
    pub name: String,
    /// Six hex digits, such as `d876e3`.
    #[n(2)]
    pub color: String,
}

impl Reference {
    pub fn asked(&self) -> Option<ReferenceAsk> {
        match self {
            Reference::Issue(issue) => {
                Some(ReferenceAsk { repository: issue.repository.clone(), number: issue.number })
            }
            Reference::PullRequest(pull_request) => Some(ReferenceAsk {
                repository: pull_request.repository.clone(),
                number: IssueNumber::try_from(pull_request.number.get()).ok()?,
            }),
            Reference::Unknown => None,
        }
    }

    pub fn about(&self) -> Option<&About> {
        match self {
            Reference::Issue(issue) => Some(&issue.summary.said.about),
            Reference::PullRequest(pull_request) => Some(&pull_request.said().about),
            Reference::Unknown => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "found", rename_all = "snake_case")]
pub enum ReferenceRead {
    /// What it found, or last found, if it can't be read now.
    Found { reference: Box<Reference> },
    /// None the hub can see, as in a private repository its token can't read.
    Missing,
    /// It couldn't be read, and nothing was known of it, for a reason that may pass.
    Unread { message: String },
    #[serde(other)]
    Unknown,
}

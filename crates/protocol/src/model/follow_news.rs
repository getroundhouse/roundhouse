//! What a follow told through its chat's queue tells, as the prompt it's told in carries it, so a client draws it from
//! what happened then rather than from the follow's record, which changes after. The words for each are here, as the
//! hub tells the agent and the worker's tools answer it.

use serde::{Deserialize, Serialize};

use super::{Follow, FollowEnd, FollowOf, FollowUntil, PullRequestNumber};

/// One event, told once. Each names the pull request it's about, and an end that's about them all names those it was
/// asked to follow.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "happened", rename_all = "snake_case")]
pub enum FollowNews {
    /// Its required checks failed, or any of them for a follow until all checks, by their names.
    ChecksFailed {
        pull_request: PullRequestNumber,
        checks: Vec<String>,
    },
    /// Outside the merge queue.
    Conflicts {
        pull_request: PullRequestNumber,
    },
    ChangesRequested {
        pull_request: PullRequestNumber,
    },
    /// It left the merge queue without merging, or the queue can't merge it.
    LeftQueue {
        pull_request: PullRequestNumber,
    },
    /// It's a draft, which can't merge until it's marked ready, told of a follow until it's merged.
    Draft {
        pull_request: PullRequestNumber,
    },
    NeedsRebase {
        pull_request: PullRequestNumber,
    },
    /// What it's stacked on, or where it merges, changed.
    StackChanged {
        pull_request: PullRequestNumber,
    },
    /// It couldn't be read. `None` when none of them could.
    Unavailable {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pull_request: Option<PullRequestNumber>,
    },
    /// Every pull request reached the follow's `until`, which ended it.
    Reached {
        until: FollowUntil,
        #[serde(default)]
        pull_requests: Vec<PullRequestNumber>,
    },
    /// It was closed without merging, which ended the follow.
    Closed {
        pull_request: PullRequestNumber,
    },
    /// GitHub has it no more, which ended the follow.
    Gone {
        pull_request: PullRequestNumber,
    },
    TimedOut {
        #[serde(default)]
        pull_requests: Vec<PullRequestNumber>,
    },
    /// The person ended it, with Stop on its line.
    StoppedByPerson {
        #[serde(default)]
        pull_requests: Vec<PullRequestNumber>,
    },
    /// News a newer hub told.
    #[serde(other)]
    Unknown,
}

impl FollowNews {
    /// Whether the follow ended with it, which is the last it tells. `None` for news this build doesn't know.
    pub fn ends_it(&self) -> Option<bool> {
        match self {
            FollowNews::ChecksFailed { .. }
            | FollowNews::Conflicts { .. }
            | FollowNews::ChangesRequested { .. }
            | FollowNews::LeftQueue { .. }
            | FollowNews::Draft { .. }
            | FollowNews::NeedsRebase { .. }
            | FollowNews::StackChanged { .. }
            | FollowNews::Unavailable { .. } => Some(false),
            FollowNews::Reached { .. }
            | FollowNews::Closed { .. }
            | FollowNews::Gone { .. }
            | FollowNews::TimedOut { .. }
            | FollowNews::StoppedByPerson { .. } => Some(true),
            FollowNews::Unknown => None,
        }
    }

    /// What `follow`'s end tells, so an end is told as it's kept. None while it's open, and for an end its agent asked
    /// for, which it knows, or one only a follow told by its task comes to. None for a kind this build doesn't know.
    pub fn of_end(follow: &Follow) -> Option<FollowNews> {
        let FollowOf::PullRequests(followed) = &follow.of else { return None };
        let pull_requests = followed.followed();
        let affected =
            (followed.watch.as_ref()).and_then(|watch| watch.affected.first()).or(pull_requests.first()).copied();
        match follow.ended?.how {
            FollowEnd::Merged | FollowEnd::ChecksPassed => {
                Some(FollowNews::Reached { until: followed.until, pull_requests })
            }
            FollowEnd::Closed => affected.map(|pull_request| FollowNews::Closed { pull_request }),
            FollowEnd::NoPullRequest => affected.map(|pull_request| FollowNews::Gone { pull_request }),
            FollowEnd::TimedOut => Some(FollowNews::TimedOut { pull_requests }),
            FollowEnd::CalledOffByPerson => Some(FollowNews::StoppedByPerson { pull_requests }),
            FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase
            | FollowEnd::Unavailable
            | FollowEnd::Cancelled
            | FollowEnd::Replaced
            | FollowEnd::Unknown => None,
        }
    }

    /// What happened, as a sentence without its full stop.
    pub fn said(&self) -> String {
        let n = |number: &PullRequestNumber| format!("#{}", number.get());
        match self {
            FollowNews::ChecksFailed { pull_request, checks } => {
                format!("{}'s checks failed: {}", n(pull_request), checks.join(", "))
            }
            FollowNews::Conflicts { pull_request } => format!("{} conflicts with its base", n(pull_request)),
            FollowNews::ChangesRequested { pull_request } => format!("Changes were requested on {}", n(pull_request)),
            FollowNews::LeftQueue { pull_request } => {
                format!("{} left the merge queue without merging", n(pull_request))
            }
            FollowNews::Draft { pull_request } => format!("{} is a draft, which can't merge", n(pull_request)),
            FollowNews::NeedsRebase { pull_request } => format!("{} needs rebasing onto its base", n(pull_request)),
            FollowNews::StackChanged { pull_request } => format!("{}'s place in its stack changed", n(pull_request)),
            FollowNews::Unavailable { pull_request: Some(pull_request) } => {
                format!("{} couldn't be read from GitHub", n(pull_request))
            }
            FollowNews::Unavailable { pull_request: None } => "The pull requests couldn't be read from GitHub".into(),
            FollowNews::Reached { until, pull_requests } => reached(*until, &all(pull_requests)),
            FollowNews::Closed { pull_request } => format!("{} was closed", n(pull_request)),
            FollowNews::Gone { pull_request } => format!("{} is gone from GitHub", n(pull_request)),
            FollowNews::TimedOut { pull_requests } => format!("Time ran out following {}", all(pull_requests)),
            FollowNews::StoppedByPerson { pull_requests } => {
                format!("The person stopped following {}", all(pull_requests))
            }
            FollowNews::Unknown => "Something happened".into(),
        }
    }
}

fn reached(until: FollowUntil, numbers: &str) -> String {
    match until {
        FollowUntil::Merged => format!("{numbers} merged"),
        FollowUntil::RequiredChecks => format!("The required checks passed on {numbers}"),
        FollowUntil::AllChecks => format!("Every check passed on {numbers}"),
        FollowUntil::Done | FollowUntil::Checks | FollowUntil::Unknown => format!("Finished following {numbers}"),
    }
}

/// Those an end that's about them all names, which a hub that kept none of them names as theirs.
fn all(numbers: &[PullRequestNumber]) -> String {
    if numbers.is_empty() {
        return "its pull requests".to_string();
    }
    PullRequestNumber::named(numbers)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn seven() -> PullRequestNumber {
        PullRequestNumber::try_from(7).unwrap()
    }

    #[test]
    fn a_problem_goes_on_an_end_doesnt_and_news_from_a_newer_hub_says_neither() {
        let failed = FollowNews::ChecksFailed { pull_request: seven(), checks: vec!["test".into()] };
        let newer: FollowNews = serde_json::from_value(json!({"happened": "reverted", "pull_request": 7})).unwrap();

        assert_eq!(failed.ends_it(), Some(false));
        assert_eq!(FollowNews::Unavailable { pull_request: None }.ends_it(), Some(false));
        let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![seven()] };
        assert_eq!(reached.ends_it(), Some(true));
        assert_eq!(FollowNews::StoppedByPerson { pull_requests: vec![seven()] }.ends_it(), Some(true));
        assert_eq!((newer.clone(), newer.ends_it()), (FollowNews::Unknown, None));
    }

    #[test]
    fn an_end_tells_what_it_was_about_and_one_its_agent_asked_for_tells_nothing() {
        let six = PullRequestNumber::try_from(6).unwrap();
        let ended = |how, affected: Vec<PullRequestNumber>| {
            let mut follow = crate::fixtures::pull_request_wait("f");
            follow.ended = Some(super::super::FollowEnded { at_ms: 2, how });
            crate::fixtures::pull_requests_of_mut(&mut follow).watch.as_mut().unwrap().affected = affected;
            FollowNews::of_end(&follow)
        };

        assert_eq!(ended(FollowEnd::Closed, vec![six]), Some(FollowNews::Closed { pull_request: six }));
        assert_eq!(ended(FollowEnd::NoPullRequest, Vec::new()), Some(FollowNews::Gone { pull_request: seven() }));
        let reached = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![seven()] };
        assert_eq!(ended(FollowEnd::ChecksPassed, Vec::new()), Some(reached));
        let stopped = ended(FollowEnd::CalledOffByPerson, Vec::new()).unwrap();
        assert_eq!(stopped.said(), "The person stopped following #7");
        assert_eq!(ended(FollowEnd::Cancelled, Vec::new()), None);
        assert_eq!(FollowNews::of_end(&crate::fixtures::pull_request_wait("f")), None, "while it's open");
    }
}

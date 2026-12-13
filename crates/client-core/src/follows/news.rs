//! A follow's news, as the chat's line says it.

use protocol::model::{FollowNews, FollowUntil, PullRequestNumber, QueueRemovalReason};

/// What sets a note apart from what's before it on its row, kept with the note's first word.
pub const APART: &str = "\u{b7}\u{a0}";

/// A follow's news as the chat's line says it: titled by what happened, then the pull request it's about, then which
/// checks failed or why it happened. An end that's something happening to a pull request is titled by that
/// alone, since the follow's line going says the follow is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewsWords {
    pub title: &'static str,
    /// The one it's about, or for an end that's about them all, those it was asked to follow.
    pub pull_requests: Vec<PullRequestNumber>,
    /// By name.
    pub checks: Option<String>,
    /// Why the pull request left the merge queue or the follow stopped.
    pub reason: Option<&'static str>,
}

/// `None` for news this build doesn't know.
pub fn words(news: &FollowNews) -> Option<NewsWords> {
    let about = |title, pull_request: &PullRequestNumber| NewsWords {
        title,
        pull_requests: vec![*pull_request],
        checks: None,
        reason: None,
    };
    let ending = |title, pull_requests: &[PullRequestNumber]| NewsWords {
        title,
        pull_requests: pull_requests.to_vec(),
        checks: None,
        reason: None,
    };
    let stopped = |why, pull_requests: &[PullRequestNumber]| NewsWords {
        reason: Some(why),
        ..ending("Stopped following", pull_requests)
    };
    Some(match news {
        FollowNews::ChecksFailed { pull_request, checks } => {
            NewsWords { checks: Some(checks.join(", ")), ..about("Checks failed", pull_request) }
        }
        FollowNews::Conflicts { pull_request } => about("Conflicts", pull_request),
        FollowNews::ChangesRequested { pull_request } => about("Changes requested", pull_request),
        FollowNews::LeftQueue { pull_request, reason } => NewsWords {
            reason: reason.map(|reason| match reason {
                QueueRemovalReason::FailedChecks => "Checks failed",
                QueueRemovalReason::MergeConflict => "Merge conflict",
                QueueRemovalReason::Manual => "Manually removed",
                QueueRemovalReason::StackInvalidated => "Stack invalidated",
                QueueRemovalReason::Unknown => "Reason unknown",
            }),
            ..about("Left the merge queue", pull_request)
        },
        FollowNews::Draft { pull_request } => about("Draft", pull_request),
        FollowNews::NeedsRebase { pull_request } => about("Needs a rebase", pull_request),
        FollowNews::StackChanged { pull_request } => about("Stack changed", pull_request),
        FollowNews::Unavailable { pull_request } => NewsWords {
            title: "Couldn't read GitHub",
            pull_requests: pull_request.iter().copied().collect(),
            checks: None,
            reason: None,
        },
        FollowNews::Reached { until, pull_requests } => ending(reached(*until), pull_requests),
        FollowNews::Closed { pull_request } => ending("Closed", std::slice::from_ref(pull_request)),
        FollowNews::Gone { pull_request } => ending("Gone from GitHub", std::slice::from_ref(pull_request)),
        FollowNews::TimedOut { pull_requests } => stopped("time ran out", pull_requests),
        FollowNews::StoppedByPerson { pull_requests, .. } => stopped("by you", pull_requests),
        // A start's news says the hub's text, as news this build doesn't know does, until #3759 draws its lines.
        FollowNews::PromptTaken { .. }
        | FollowNews::PromptDropped { .. }
        | FollowNews::SettingsRefused { .. }
        | FollowNews::ChatNotStarted { .. }
        | FollowNews::NotMade { .. }
        | FollowNews::CutOff { .. }
        | FollowNews::Unknown => return None,
    })
}

fn reached(until: FollowUntil) -> &'static str {
    match until {
        FollowUntil::Merged => "Merged",
        FollowUntil::RequiredChecks | FollowUntil::AllChecks | FollowUntil::Checks => "Checks passed",
        FollowUntil::Done | FollowUntil::Unknown => "Done",
    }
}

impl NewsWords {
    /// On one line, as the command line prints it.
    pub fn in_a_line(&self) -> String {
        let named = match self.pull_requests.as_slice() {
            [] => self.title.to_string(),
            numbers => format!("{} {}", self.title, PullRequestNumber::named(numbers)),
        };
        let checked = match &self.checks {
            Some(checks) => format!("{named}: {checks}"),
            None => named,
        };
        match self.reason {
            Some(reason) => format!("{checked} {APART}{reason}"),
            None => checked,
        }
    }
}

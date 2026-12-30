use super::{FailedCheck, FollowNews, QueueRemovalReason};
use crate::link::Link;
use crate::model::{FollowUntil, PullRequestNumber, start_news};

impl FollowNews {
    /// What happened, as a sentence without its full stop.
    pub fn said(&self) -> String {
        let n = |number: &PullRequestNumber| format!("#{}", number.get());
        match self {
            FollowNews::Chat { chat, event } => event.said(chat),
            FollowNews::CheckFailure { pull_request, checks, check_revision, early, .. } => {
                let at = check_revision.as_ref().map_or_else(String::new, |rev| format!(" at {rev}"));
                let pending = if *early { " while required checks were pending" } else { "" };
                format!("On {}{at}, {} failed{pending}", n(pull_request), FailedCheck::named(checks))
            }
            FollowNews::ChecksFailed { pull_request, checks } => {
                format!("{}'s checks failed: {}", n(pull_request), checks.join(", "))
            }
            FollowNews::Conflicts { pull_request } => format!("{} conflicts with its base", n(pull_request)),
            FollowNews::ChangesRequested { pull_request } => format!("Changes were requested on {}", n(pull_request)),
            FollowNews::LeftQueue { pull_request, reason } => {
                format!("{} {}", n(pull_request), left_queue(*reason))
            }
            FollowNews::Draft { pull_request } => format!("{} is a draft, which can't merge", n(pull_request)),
            FollowNews::NeedsRebase { pull_request } => format!("{} needs rebasing onto its base", n(pull_request)),
            FollowNews::StackChanged { pull_request } => format!("{}'s place in its stack changed", n(pull_request)),
            FollowNews::Unavailable { pull_request: Some(pull_request) } => {
                format!("{} couldn't be read from GitHub", n(pull_request))
            }
            FollowNews::Unavailable { pull_request: None } => "The pull requests couldn't be read from GitHub".into(),
            FollowNews::Reached { until, pull_requests, merged } => reached(*until, pull_requests, merged),
            FollowNews::Closed { pull_request } | FollowNews::PullRequestClosed { pull_request } => {
                format!("{} was closed", n(pull_request))
            }
            FollowNews::Reopened { pull_request } => format!("{} reopened", n(pull_request)),
            FollowNews::FinishedWithClosures { until, satisfied, closed, merged } => {
                let closed = format!("{} closed without merging", all(closed));
                if satisfied.is_empty() { closed } else { format!("{}. {closed}", reached(*until, satisfied, merged)) }
            }
            FollowNews::Gone { pull_request } => format!("{} is gone from GitHub", n(pull_request)),
            FollowNews::TimedOut { pull_requests } => format!("Time ran out following {}", all(pull_requests)),
            FollowNews::StoppedByPerson { workspace: Some(workspace), .. } => {
                format!("The person stopped following the start of {}", Link::Workspace(workspace.clone()))
            }
            FollowNews::StoppedByPerson { pull_requests, workspace: None } => {
                format!("The person stopped following {}", all(pull_requests))
            }
            FollowNews::PromptTaken { workspace, chat, setup, .. } => start_news::taken(workspace, chat, *setup),
            FollowNews::PromptDropped { workspace, chat, why, .. } => {
                start_news::dropped(workspace, chat.as_ref(), *why)
            }
            FollowNews::SettingsRefused { workspace, chat, why, .. } => start_news::refused(workspace, chat, why),
            FollowNews::ChatNotStarted { workspace, why, .. } => {
                format!("Roundhouse made {} but couldn't start its chat ({why})", Link::Workspace(workspace.clone()))
            }
            FollowNews::NotMade { workspace, why, .. } => {
                format!("Roundhouse couldn't make {}: {why}", Link::Workspace(workspace.clone()))
            }
            FollowNews::CutOff { workspace, .. } => {
                format!("Roundhouse restarted while making {}, so it's gone", Link::Workspace(workspace.clone()))
            }
            FollowNews::Unknown => "Something happened".into(),
        }
    }
}

fn left_queue(reason: Option<QueueRemovalReason>) -> &'static str {
    match reason {
        Some(QueueRemovalReason::FailedChecks) => "left the merge queue because checks failed",
        Some(QueueRemovalReason::MergeConflict) => "left the merge queue because of a merge conflict",
        Some(QueueRemovalReason::Manual) => "was manually removed from the merge queue",
        Some(QueueRemovalReason::StackInvalidated) => "left the merge queue because its stack was invalidated",
        Some(QueueRemovalReason::Unknown) => "left the merge queue for an unknown reason",
        None => "left the merge queue without merging",
    }
}

impl FailedCheck {
    pub fn named(checks: &[Self]) -> String {
        checks
            .iter()
            .map(|check| match check.required {
                Some(true) => format!("{} (required)", check.name),
                Some(false) => format!("{} (not directly required)", check.name),
                None => check.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn reached(until: FollowUntil, satisfied: &[PullRequestNumber], merged: &[PullRequestNumber]) -> String {
    let passed: Vec<_> = satisfied.iter().copied().filter(|n| !merged.contains(n)).collect();
    if !merged.is_empty() && passed.is_empty() {
        return format!("{} merged", all(merged));
    }
    let numbers = all(&passed);
    let result = match until {
        FollowUntil::Merged => format!("{numbers} merged"),
        FollowUntil::RequiredChecks => format!("The required checks passed on {numbers}"),
        FollowUntil::AllChecks => format!("Every check passed on {numbers}"),
        FollowUntil::Done | FollowUntil::Checks | FollowUntil::Unknown => format!("Finished following {numbers}"),
    };
    if merged.is_empty() { result } else { format!("{result} and {} merged", all(merged)) }
}

/// Those an end that's about them all names, which a hub that kept none of them names as theirs.
fn all(numbers: &[PullRequestNumber]) -> String {
    if numbers.is_empty() {
        return "its pull requests".to_string();
    }
    PullRequestNumber::named(numbers)
}

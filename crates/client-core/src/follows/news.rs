//! A follow's news, as the chat and the outline say it.

use protocol::client::chat_references::ChatReference;
use protocol::link::Link;
use protocol::model::{
    ChatId, FailedCheck, FollowNews, FollowUntil, PromptDrop, PullRequestNumber, QueueRemovalReason, SetupStatus,
    WorkspaceId,
};

use crate::records::Snapshot;

/// What sets a note apart from what's before it on its row, kept with the note's first word.
pub const APART: &str = "\u{b7}\u{a0}";

/// Each line names one destination, even when the agent received both links.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    PullRequests(Vec<PullRequestNumber>),
    Workspace(WorkspaceId),
    Chat(ChatId),
    /// Creation failed and the workspace record went with it.
    Gone(String),
}

impl Subject {
    fn named(&self, records: &Snapshot) -> String {
        let named = |name: Option<&str>, link: Link| name.map_or_else(|| link.kind().to_string(), str::to_owned);
        match self {
            Subject::PullRequests(numbers) => PullRequestNumber::named(numbers),
            Subject::Workspace(id) => named(self.live_name(records), Link::Workspace(id.clone())),
            Subject::Chat(id) => named(self.live_name(records), Link::Chat(id.clone())),
            Subject::Gone(name) => name.clone(),
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Workspace(_) | Self::Chat(_))
    }

    /// Only chips for these two can be renamed by a later record.
    pub fn live_name<'a>(&self, records: &'a Snapshot) -> Option<&'a str> {
        match self {
            Self::Workspace(id) => records.workspace(id).map(protocol::client::chat_lists::WorkspaceRow::label),
            Self::Chat(id) => records.chat_reference(id).map(ChatReference::label),
            Self::PullRequests(_) | Self::Gone(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    Summary(String),
    Reason(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewsWords {
    pub title: &'static str,
    pub subject: Subject,
    pub detail: Option<Detail>,
}

impl NewsWords {
    fn new(title: &'static str, subject: Subject) -> Self {
        Self { title, subject, detail: None }
    }

    fn reason(mut self, reason: impl Into<String>) -> Self {
        self.detail = Some(Detail::Reason(reason.into()));
        self
    }

    fn summary(mut self, words: impl Into<String>) -> Self {
        self.detail = Some(Detail::Summary(words.into()));
        self
    }

    /// The outline and accessible label use the names on the chips.
    pub fn in_a_line(&self, records: &Snapshot) -> String {
        let name = self.subject.named(records);
        let mut line = self.title.to_owned();
        if !name.is_empty() {
            line.push(' ');
            line.push_str(&name);
        }
        match &self.detail {
            Some(Detail::Summary(words)) => format!("{line}: {words}"),
            Some(Detail::Reason(why)) => format!("{line} {APART}{why}"),
            None => line,
        }
    }
}

/// Unknown events keep the hub's text, even when a newer hub introduces a new kind of follow.
pub fn words(news: &FollowNews) -> Option<NewsWords> {
    let about = |title, number: &PullRequestNumber| NewsWords::new(title, Subject::PullRequests(vec![*number]));
    let ending = |title, numbers: &[PullRequestNumber]| NewsWords::new(title, Subject::PullRequests(numbers.to_vec()));
    Some(match news {
        FollowNews::Chat { chat, event } => return chat_news(chat, event),
        FollowNews::CheckFailure { pull_request, checks, early, .. } => check_failure(*pull_request, checks, *early),
        FollowNews::ChecksFailed { pull_request, checks } => {
            about("Checks failed", pull_request).summary(checks.join(", "))
        }
        FollowNews::Conflicts { pull_request } => about("Conflicts", pull_request),
        FollowNews::ChangesRequested { pull_request } => about("Changes requested", pull_request),
        FollowNews::LeftQueue { pull_request, reason } => {
            let line = about("Left the merge queue", pull_request);
            match reason {
                Some(why) => line.reason(removed(*why)),
                None => line,
            }
        }
        FollowNews::Draft { pull_request } => about("Draft", pull_request),
        FollowNews::NeedsRebase { pull_request } => about("Needs a rebase", pull_request),
        FollowNews::StackChanged { pull_request } => about("Stack changed", pull_request),
        FollowNews::Unavailable { pull_request } => ending("Couldn't read GitHub", pull_request.as_slice()),
        FollowNews::Reached { until, pull_requests, merged } => finished(*until, pull_requests, merged, &[]),
        FollowNews::Closed { pull_request } | FollowNews::PullRequestClosed { pull_request } => {
            about("Closed", pull_request)
        }
        FollowNews::Reopened { pull_request } => about("Reopened", pull_request),
        FollowNews::FinishedWithClosures { until, satisfied, closed, merged } => {
            finished(*until, satisfied, merged, closed)
        }
        FollowNews::Gone { pull_request } => about("Gone from GitHub", pull_request),
        FollowNews::TimedOut { pull_requests } => ending("Stopped following", pull_requests).reason("time ran out"),
        FollowNews::StoppedByPerson { workspace, pull_requests } => {
            let subject = match workspace {
                Some(id) => Subject::Workspace(id.clone()),
                None => Subject::PullRequests(pull_requests.clone()),
            };
            NewsWords::new("Stopped following", subject).reason("by you")
        }
        FollowNews::PromptTaken { chat, setup, .. } => sent(chat, *setup),
        FollowNews::PromptDropped { workspace, chat, why, .. } => dropped(workspace, chat.as_ref(), *why),
        FollowNews::SettingsRefused { chat, why, .. } => {
            NewsWords::new("Prompt not sent", Subject::Chat(chat.clone())).summary(why)
        }
        FollowNews::ChatNotStarted { workspace, why, .. } => {
            NewsWords::new("Chat not started", Subject::Workspace(workspace.clone())).summary(why)
        }
        FollowNews::NotMade { name, why, .. } => {
            NewsWords::new("Couldn’t create", Subject::Gone(name.clone())).summary(why)
        }
        FollowNews::CutOff { name, .. } => {
            NewsWords::new("Couldn’t create", Subject::Gone(name.clone())).reason("hub restarted")
        }
        FollowNews::Unknown => return None,
    })
}

fn chat_news(id: &ChatId, event: &protocol::model::ChatNews) -> Option<NewsWords> {
    use protocol::model::{ChatNews, FailureKind, StoppedBy};
    let line = |title| NewsWords::new(title, Subject::Chat(id.clone()));
    Some(match event {
        ChatNews::TurnEnded { background, .. } => {
            let words = line("Turn ended");
            if background.is_empty() { words } else { words.summary(running(background)) }
        }
        ChatNews::TurnStopped { stopped_by, .. } => match stopped_by {
            StoppedBy::Person => line("Stopped").reason("by you"),
            StoppedBy::Unknown => line("Stopped"),
            StoppedBy::Chat { .. } => line("Stopped").reason("by another chat"),
        },
        ChatNews::Failed { failure, .. } => {
            let words = line("Failed");
            if let Some(message) = &failure.message {
                words.summary(message)
            } else if failure.kind == FailureKind::AgentExited {
                words.summary("The agent exited before its turn ended.")
            } else {
                words
            }
        }
        ChatNews::Asked { first_question, .. } => line("Asked").summary(first_question),
        ChatNews::Proposed { title, .. } => line("Proposed").summary(title),
        ChatNews::PlanWaiting { title } => {
            let words = line("Waiting for you");
            match title {
                Some(heading) => words.summary(format!("to approve its plan, {heading}")),
                None => words.summary("to approve its plan"),
            }
        }
        ChatNews::PermissionRequested { what, .. } => line("Waiting for you").summary(what),
        ChatNews::ChatClosed => line("Stopped following").reason("chat closed"),
        ChatNews::WorkspaceArchived => line("Stopped following").reason("workspace archived"),
        ChatNews::StoppedByPerson => line("Stopped following").reason("by you"),
        ChatNews::Unknown => return None,
    })
}

fn running(tasks: &[protocol::event::TaskKind]) -> String {
    use protocol::event::TaskKind;
    let mut counts = Vec::new();
    for (kind, word) in [
        (TaskKind::Command, "command"),
        (TaskKind::Subagent, "subagent"),
        (TaskKind::Monitor, "monitor"),
        (TaskKind::Wait, "wait"),
    ] {
        let n = tasks.iter().filter(|&&k| k == kind).count();
        if n > 0 {
            let plural = if n == 1 { "" } else { "s" };
            counts.push(format!("{n} {word}{plural}"));
        }
    }
    format!("{} still running", counts.join(", "))
}

fn sent(chat: &ChatId, setup: SetupStatus) -> NewsWords {
    let line = NewsWords::new("Prompt sent", Subject::Chat(chat.clone()));
    match setup {
        SetupStatus::Failed { code: Some(code) } => line.reason(format!("setup failed (exit {code})")),
        SetupStatus::Failed { code: None } => line.reason("setup stopped"),
        SetupStatus::NotStarted | SetupStatus::Running | SetupStatus::Succeeded | SetupStatus::Unknown => line,
    }
}

fn dropped(workspace: &WorkspaceId, chat: Option<&ChatId>, why: PromptDrop) -> NewsWords {
    let target = match chat {
        Some(id) => Subject::Chat(id.clone()),
        None => Subject::Workspace(workspace.clone()),
    };
    let line = NewsWords::new("Prompt not sent", target.clone());
    match why {
        PromptDrop::Unconfirmed => NewsWords::new("Couldn’t confirm delivery", target),
        PromptDrop::Archived => line.reason("workspace archived"),
        PromptDrop::ChatClosed => line.reason("chat closed"),
        PromptDrop::Removed => line.reason("removed from queue"),
        PromptDrop::NotTaken => line.reason("agent couldn’t accept it"),
        PromptDrop::Unknown => line,
    }
}

fn removed(reason: QueueRemovalReason) -> &'static str {
    match reason {
        QueueRemovalReason::FailedChecks => "Checks failed",
        QueueRemovalReason::MergeConflict => "Merge conflict",
        QueueRemovalReason::Manual => "Manually removed",
        QueueRemovalReason::StackInvalidated => "Stack invalidated",
        QueueRemovalReason::Unknown => "Reason unknown",
    }
}

fn check_failure(number: PullRequestNumber, checks: &[FailedCheck], early: bool) -> NewsWords {
    let subject = Subject::PullRequests(vec![number]);
    let names = FailedCheck::named(checks);
    if early {
        NewsWords::new("Early warning", subject).summary(format!("{names} failed while required checks were pending"))
    } else {
        NewsWords::new("Checks failed", subject).summary(names)
    }
}

fn finished(
    until: FollowUntil,
    satisfied: &[PullRequestNumber],
    merged: &[PullRequestNumber],
    closed: &[PullRequestNumber],
) -> NewsWords {
    if satisfied.is_empty() && !closed.is_empty() {
        return NewsWords::new("Closed", Subject::PullRequests(closed.to_vec()));
    }
    let passed: Vec<_> = satisfied.iter().copied().filter(|n| !merged.contains(n)).collect();
    let mut details = Vec::new();
    let line = if !merged.is_empty() && passed.is_empty() {
        NewsWords::new("Merged", Subject::PullRequests(merged.to_vec()))
    } else {
        if !merged.is_empty() {
            details.push(format!("Merged {}", PullRequestNumber::named(merged)));
        }
        NewsWords::new(reached(until), Subject::PullRequests(passed))
    };
    if !closed.is_empty() {
        details.push(format!("Closed {}", PullRequestNumber::named(closed)));
    }
    if details.is_empty() { line } else { line.reason(details.join(&format!(" {APART}"))) }
}

fn reached(until: FollowUntil) -> &'static str {
    match until {
        FollowUntil::Merged => "Merged",
        FollowUntil::RequiredChecks | FollowUntil::AllChecks | FollowUntil::Checks => "Checks passed",
        FollowUntil::Done | FollowUntil::Unknown => "Done",
    }
}

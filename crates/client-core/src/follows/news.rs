//! A follow's news, as the chat, the outline and the queue say it.

use protocol::link::Link;
use protocol::model::{
    FollowNews, FollowUntil, PromptDrop, PullRequestNumber, QueueRemovalReason, Session, SessionId, SetupStatus,
    Workspace, WorkspaceId,
};

use crate::records::Snapshot;

/// What sets a note apart from what's before it on its row, kept with the note's first word.
pub const APART: &str = "\u{b7}\u{a0}";

/// Each line names one destination, even when the agent received both links.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    PullRequests(Vec<PullRequestNumber>),
    Workspace(WorkspaceId),
    Chat(SessionId),
    /// Creation failed and the workspace record went with it.
    Gone(String),
}

impl Subject {
    pub fn with_link(&self, records: &Snapshot) -> String {
        self.named(records, true)
    }

    fn named(&self, records: &Snapshot, links: bool) -> String {
        let named = |name: Option<&str>, link: Link| match name {
            Some(name) if links => format!("{name} ({link})"),
            Some(name) => name.to_owned(),
            None if links => link.to_string(),
            None => link.kind().to_string(),
        };
        match self {
            Subject::PullRequests(numbers) => PullRequestNumber::named(numbers),
            Subject::Workspace(id) => named(self.live_name(records), Link::Workspace(id.clone())),
            Subject::Chat(id) => named(self.live_name(records), Link::Session(id.clone())),
            Subject::Gone(name) => name.clone(),
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Workspace(_) | Self::Chat(_))
    }

    /// Only chips for these two can be renamed by a later record.
    pub fn live_name<'a>(&self, records: &'a Snapshot) -> Option<&'a str> {
        match self {
            Self::Workspace(id) => records.workspace(id).map(Workspace::label),
            Self::Chat(id) => records.session(id).map(Session::label),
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
        self.render(records, false)
    }

    /// On the command line the link is written beside the name.
    pub fn with_link(&self, records: &Snapshot) -> String {
        self.render(records, true)
    }

    fn render(&self, records: &Snapshot, links: bool) -> String {
        let name = self.subject.named(records, links);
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
        FollowNews::Chat { session, event } => return chat_news(session, event),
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
        FollowNews::Reached { until, pull_requests } => ending(reached(*until), pull_requests),
        FollowNews::Closed { pull_request } => about("Closed", pull_request),
        FollowNews::Gone { pull_request } => about("Gone from GitHub", pull_request),
        FollowNews::TimedOut { pull_requests } => ending("Stopped following", pull_requests).reason("time ran out"),
        FollowNews::StoppedByPerson { workspace, pull_requests } => {
            let subject = match workspace {
                Some(id) => Subject::Workspace(id.clone()),
                None => Subject::PullRequests(pull_requests.clone()),
            };
            NewsWords::new("Stopped following", subject).reason("by you")
        }
        FollowNews::PromptTaken { session, setup, .. } => sent(session, *setup),
        FollowNews::PromptDropped { workspace, session, why, .. } => dropped(workspace, session.as_ref(), *why),
        FollowNews::SettingsRefused { session, why, .. } => {
            NewsWords::new("Prompt not sent", Subject::Chat(session.clone())).summary(why)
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

fn chat_news(id: &SessionId, event: &protocol::model::ChatNews) -> Option<NewsWords> {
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

fn sent(session: &SessionId, setup: SetupStatus) -> NewsWords {
    let line = NewsWords::new("Prompt sent", Subject::Chat(session.clone()));
    match setup {
        SetupStatus::Failed { code: Some(code) } => line.reason(format!("setup failed (exit {code})")),
        SetupStatus::Failed { code: None } => line.reason("setup stopped"),
        SetupStatus::NotStarted | SetupStatus::Running | SetupStatus::Succeeded | SetupStatus::Unknown => line,
    }
}

fn dropped(workspace: &WorkspaceId, session: Option<&SessionId>, why: PromptDrop) -> NewsWords {
    let target = match session {
        Some(id) => Subject::Chat(id.clone()),
        None => Subject::Workspace(workspace.clone()),
    };
    let line = NewsWords::new("Prompt not sent", target);
    match why {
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

fn reached(until: FollowUntil) -> &'static str {
    match until {
        FollowUntil::Merged => "Merged",
        FollowUntil::RequiredChecks | FollowUntil::AllChecks | FollowUntil::Checks => "Checks passed",
        FollowUntil::Done | FollowUntil::Unknown => "Done",
    }
}

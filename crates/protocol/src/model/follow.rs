//! What the hub keeps of an agent following something, of one of a few kinds. One told by the task of the wait tool
//! that started it ends at the first problem. One told through its chat's queue tells each event once, and goes on past
//! a problem until its condition. A chat can have several open.

use serde::{Deserialize, Deserializer, Serialize};

use super::{CheckState, FollowId, PrState, PullRequest, SessionId, ToolUseId, WorkspaceId};

/// Its serialized form is the one a wait had, with `kind` and that kind's fields after the rest, since a worker's wait
/// asks carry it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub id: FollowId,
    /// The chat following, and its workspace.
    pub session_id: SessionId,
    pub workspace_id: WorkspaceId,
    /// The call that started it, so the same call asking again, as a CLI does when it reconnects, gets the follow it
    /// started. `None` when the CLI didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    pub started_at_ms: i64,
    /// `None` while it's open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<FollowEnded>,
    /// Left out for one told by its task, so every wait kept from before follows were told any other way reads as one.
    #[serde(default, skip_serializing_if = "ToldBy::is_task")]
    pub told_by: ToldBy,
    #[serde(flatten)]
    pub of: FollowOf,
}

/// What a follow follows, and until when, named by `kind`.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FollowOf {
    PullRequests(PullRequestFollow),
    /// A workspace a chat's agent started, until the agent of the workspace's chat has the prompt it was given.
    Start {
        workspace: WorkspaceId,
    },
    Chat {
        session: SessionId,
    },
    /// One a newer hub follows.
    Unknown,
}

/// One without a kind follows pull requests, as every follow did before kinds, so a hub from before them is read.
impl<'de> Deserialize<'de> for FollowOf {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(remote = "FollowOf", tag = "kind", rename_all = "snake_case")]
        enum Named {
            PullRequests(PullRequestFollow),
            Start {
                workspace: WorkspaceId,
            },
            Chat {
                session: SessionId,
            },
            #[serde(other)]
            Unknown,
        }
        let mut fields = serde_json::Map::deserialize(deserializer)?;
        fields.entry("kind").or_insert_with(|| "pull_requests".into());
        Named::deserialize(serde_json::Value::Object(fields)).map_err(serde::de::Error::custom)
    }
}

/// What a follow of pull requests follows, which was all of a follow before kinds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestFollow {
    /// The legacy branch PR, or the first explicitly requested number. `watch` carries an explicit follow's scope.
    pub number: u64,
    pub until: FollowUntil,
    /// `None` for an ended follow the singular `wait_for_pull_request` tool started on the workspace's own pull
    /// request.
    #[serde(default, rename = "watching", skip_serializing_if = "Option::is_none")]
    pub watch: Option<Box<super::PullRequestWatch>>,
}

/// How what happens on a follow reaches its agent, which is one way only, since an agent told both ways would hear it
/// twice.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToldBy {
    /// The MCP task of the wait tool an older worker gave its agent, which the agent asks after. It ends at the first
    /// problem, as that tool says.
    #[default]
    Task,
    /// A prompt the hub writes into the following chat's queue for each event. It keeps going past a problem until its
    /// `until`.
    Queue,
    /// One a newer hub wrote.
    #[serde(other)]
    Unknown,
}

impl ToldBy {
    pub fn is_task(&self) -> bool {
        matches!(self, ToldBy::Task)
    }
}

/// What ends a follow, beyond the pull request being done or needing the agent, which always do.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FollowUntil {
    /// Merged or closed, or something only the agent can deal with. *Unconfirmed*
    #[default]
    #[n(1)]
    Done,
    /// Ends as `Done` does, and also once its checks have run and none failed, so the agent can then queue it.
    /// *Unconfirmed*
    #[n(2)]
    Checks,
    #[n(3)]
    RequiredChecks,
    #[n(4)]
    AllChecks,
    #[n(5)]
    Merged,
    /// One a newer worker sent, which waits as `Done` does.
    #[serde(other)]
    #[n(6)]
    Unknown,
}

impl FollowUntil {
    /// The checks of `pull_request` that failed which a follow until this goes by: every check for one until all of
    /// them pass, and otherwise the required ones. None while it isn't open, or while the merge queue has it, since the
    /// queue owns one it's merging.
    pub fn failed_checks(self, pull_request: &PullRequest) -> Vec<&str> {
        let summary = pull_request.said();
        if summary.state != PrState::Open || summary.queue.is_some_and(super::QueueState::holds) {
            return Vec::new();
        }
        let every = self == FollowUntil::AllChecks;
        let checks = pull_request.checks_said().into_iter().flat_map(|checks| &checks.checks);
        checks
            .filter(|check| (every || check.required) && check.state == CheckState::Failed)
            .map(|check| check.name.as_str())
            .collect()
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowEnded {
    #[n(1)]
    pub at_ms: i64,
    #[n(2)]
    pub how: FollowEnd,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FollowEnd {
    #[n(1)]
    Merged,
    #[n(2)]
    Closed,
    /// Outside the merge queue.
    #[n(3)]
    Conflicts,
    #[n(4)]
    ChecksFailed,
    #[n(5)]
    ChangesRequested,
    /// It left the merge queue without merging, or the queue can't merge it.
    #[n(6)]
    LeftQueue,
    /// It's a draft, which ends a follow until it's done, since a draft can't merge until it's marked ready.
    #[n(7)]
    Draft,
    /// Its checks passed, which ends a follow until they do.
    #[n(8)]
    ChecksPassed,
    /// The branch has no pull request any more, or has another one.
    #[n(9)]
    NoPullRequest,
    #[n(10)]
    StackChanged,
    #[n(11)]
    NeedsRebase,
    #[n(12)]
    TimedOut,
    #[n(13)]
    Unavailable,
    /// Called off by its agent. One told by its task is also called off this way by closing its chat or archiving its
    /// workspace.
    #[n(14)]
    Cancelled,
    /// Called off by the person, with Stop on its line. One told through its chat's queue is also called off this way
    /// by closing its chat or archiving its workspace, which the person does too.
    #[n(15)]
    CalledOffByPerson,
    /// Called off by a subsequent wait on a hub that allows one active wait per chat.
    #[n(16)]
    Replaced,
    /// The agent of the chat a start made took the prompt.
    #[n(17)]
    PromptTaken,
    /// The prompt never reached the agent of the chat a start made, or that chat couldn't be started.
    #[n(18)]
    PromptNotTaken,
    /// The workspace a start was making couldn't be made, or the hub stopped while making it, so it's gone.
    #[n(19)]
    NotMade,
    #[n(20)]
    ChatClosed,
    #[n(21)]
    WorkspaceArchived,
    #[serde(other)]
    #[n(22)]
    Unknown,
}

impl FollowEnd {
    pub fn called_off(self) -> bool {
        match self {
            FollowEnd::Cancelled | FollowEnd::CalledOffByPerson | FollowEnd::Replaced => true,
            FollowEnd::Merged
            | FollowEnd::Closed
            | FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::ChecksPassed
            | FollowEnd::NoPullRequest
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase
            | FollowEnd::TimedOut
            | FollowEnd::Unavailable
            | FollowEnd::PromptTaken
            | FollowEnd::PromptNotTaken
            | FollowEnd::ChatClosed
            | FollowEnd::WorkspaceArchived
            | FollowEnd::NotMade
            | FollowEnd::Unknown => false,
        }
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Watching {
    /// The branch's pull request, for a wait asked for with no numbers.
    #[n(1)]
    Branch {
        #[n(1)]
        number: u64,
        #[n(2)]
        until: FollowUntil,
    },
    /// The pull requests asked for, with the lower ones of a stack, as it last read them.
    #[n(2)]
    PullRequests {
        #[n(1)]
        numbers: Vec<u64>,
        #[n(2)]
        until: FollowUntil,
    },
    #[serde(other)]
    #[n(3)]
    Unknown,
}

/// A completed wait omits the follow's pull request snapshots to keep them out of the log.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EndedWait {
    #[n(1)]
    pub id: FollowId,
    #[n(2)]
    pub watching: Watching,
    /// `None` when the hub hadn't recorded its end, as when its tool answered with an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub ended: Option<FollowEnded>,
}

impl From<&Follow> for EndedWait {
    fn from(follow: &Follow) -> Self {
        let watching = match &follow.of {
            FollowOf::PullRequests(followed) => followed.watching(),
            FollowOf::Start { .. } | FollowOf::Chat { .. } | FollowOf::Unknown => Watching::Unknown,
        };
        EndedWait { id: follow.id.clone(), watching, ended: follow.ended }
    }
}

impl PullRequestFollow {
    /// Those it was asked to follow, rather than the ones below them in their stacks, which it reads too.
    pub fn followed(&self) -> Vec<super::PullRequestNumber> {
        match &self.watch {
            Some(watch) => watch.requested.numbers().to_vec(),
            None => super::PullRequestNumber::try_from(self.number).into_iter().collect(),
        }
    }

    pub fn watching(&self) -> Watching {
        match &self.watch {
            Some(watch) => Watching::PullRequests {
                numbers: watch.numbers().iter().map(|number| number.get()).collect(),
                until: self.until,
            },
            None => Watching::Branch { number: self.number, until: self.until },
        }
    }

    /// What a wait that `ended` so reports, if it watched explicit pull requests.
    pub fn result(&self, ended: FollowEnded) -> Option<super::PullRequestWaitResult> {
        let watch = *self.watch.clone()?;
        let outcome = match ended.how {
            FollowEnd::Merged | FollowEnd::ChecksPassed => super::WaitOutcome::Reached,
            FollowEnd::TimedOut => super::WaitOutcome::TimedOut,
            FollowEnd::Unavailable => super::WaitOutcome::Unavailable,
            FollowEnd::Cancelled | FollowEnd::CalledOffByPerson | FollowEnd::Replaced => super::WaitOutcome::Cancelled,
            // Only a start's follow ends so.
            FollowEnd::PromptTaken
            | FollowEnd::PromptNotTaken
            | FollowEnd::ChatClosed
            | FollowEnd::WorkspaceArchived
            | FollowEnd::NotMade
            | FollowEnd::Unknown => super::WaitOutcome::Unknown,
            FollowEnd::Closed
            | FollowEnd::Conflicts
            | FollowEnd::ChecksFailed
            | FollowEnd::ChangesRequested
            | FollowEnd::LeftQueue
            | FollowEnd::Draft
            | FollowEnd::NoPullRequest
            | FollowEnd::StackChanged
            | FollowEnd::NeedsRebase => super::WaitOutcome::NeedsAttention,
        };
        Some(super::PullRequestWaitResult { outcome, reason: ended.how, ended_at_ms: ended.at_ms, watch })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{checked, pull_request};
    use crate::model::QueueState;

    /// The fixture's checks are all required, so one optional failure is added to tell the two kinds of follow apart.
    #[test]
    fn a_follow_goes_by_the_failed_checks_it_counts_while_its_pull_request_is_open_and_out_of_the_queue() {
        let mut failing = checked(pull_request(7), 1, 1, 0);
        let optional = |checks: &mut crate::model::Checks| {
            let mut extra = checks.checks[1].clone();
            (extra.name, extra.required) = ("lint".into(), false);
            checks.checks.push(extra);
        };
        optional(&mut failing.checks.as_mut().unwrap().said);
        let with = |change: &dyn Fn(&mut crate::model::Summary)| {
            let mut pr = failing.clone();
            change(&mut pr.summary.said);
            pr
        };
        let (queued, merged) =
            (with(&|pr| pr.queue = Some(QueueState::Queued)), with(&|pr| pr.state = PrState::Merged));
        let left = with(&|pr| pr.queue = Some(QueueState::Unmergeable));
        let required = FollowUntil::RequiredChecks.failed_checks(&failing);

        assert_eq!(FollowUntil::AllChecks.failed_checks(&failing).len(), required.len() + 1, "and the optional one");
        assert_eq!(required.len(), 1);
        assert_eq!(FollowUntil::Merged.failed_checks(&failing), required);
        assert_eq!(FollowUntil::RequiredChecks.failed_checks(&left), required, "the queue gave it up");
        for held in [&queued, &merged] {
            assert_eq!(FollowUntil::AllChecks.failed_checks(held), Vec::<&str>::new());
        }
    }

    #[test]
    fn a_follow_reads_back_as_itself_and_one_from_a_newer_hub_reads_as_unknown() {
        let follow = Follow {
            id: "w".into(),
            session_id: "s".into(),
            workspace_id: "v".into(),
            call: Some("toolu_1".into()),
            started_at_ms: 5,
            ended: Some(FollowEnded { at_ms: 9, how: FollowEnd::LeftQueue }),
            told_by: ToldBy::Queue,
            of: FollowOf::PullRequests(PullRequestFollow { number: 12, until: FollowUntil::Checks, watch: None }),
        };
        let json = serde_json::to_string(&follow).unwrap();

        assert_eq!(serde_json::from_str::<Follow>(&json).unwrap(), follow);
        let newer: FollowEnd = serde_json::from_str(r#""reverted""#).unwrap();
        let until: FollowUntil = serde_json::from_str(r#""review""#).unwrap();
        let told_by: ToldBy = serde_json::from_str(r#""a_monitor""#).unwrap();
        assert_eq!((newer, until, told_by), (FollowEnd::Unknown, FollowUntil::Unknown, ToldBy::Unknown));
    }
}

use client_core::marking::Mark;
use gpui_kit::assets::IconName;
use look::{Sign, Signal, Work};
use protocol::client::chat_lists::{Work as ChatWork, WorkspaceRow};
use protocol::model::{Phase, PullRequestSaid, SetupStatus, Standing};

/// Waiting and unread replies stand out in the name beside the mark.
pub fn workspace_signal(workspace: &WorkspaceRow) -> Signal {
    let activity = &workspace.activity;
    if workspace.setup == SetupStatus::Running {
        Signal::SettingUp
    } else if activity.working > 0 {
        Signal::Working
    } else if activity.stopped_short > 0 {
        Signal::Failed
    } else if activity.background > 0 {
        Signal::Background
    } else {
        Signal::Idle
    }
}

pub fn chat_signal(work: ChatWork) -> Signal {
    match work {
        ChatWork::Working => Signal::Working,
        ChatWork::Background => Signal::Background,
        ChatWork::Failed => Signal::Failed,
        ChatWork::Idle | ChatWork::Unknown => Signal::Idle,
    }
}

/// The pull request's work as the hub last said it, however long ago.
pub fn recorded_work(row: &WorkspaceRow) -> Work {
    row.pull_request.map_or(Work::NoPr, |pr| colour(pr.phase))
}

/// What it is, as GitHub colours it, whatever's in the way of merging it, which the bar's [`sign`] and words say. So
/// a draft with conflicts is grey, and an open one with failed checks green.
pub fn work(pull_request: Option<&PullRequestSaid>) -> Work {
    let Some(said) = pull_request else { return Work::NoPr };
    colour(said.summary.phase())
}

fn colour(phase: Phase) -> Work {
    match phase {
        Phase::Merged => Work::Merged,
        Phase::Closed => Work::Closed,
        Phase::Queued(_) => Work::Queued,
        Phase::Draft => Work::Draft,
        // A state this version doesn't know is still a pull request on GitHub, as far as anyone here knows.
        Phase::Open | Phase::Unknown => Work::Open,
    }
}

/// Shown as no pull request, since any other colour says what it is.
pub fn work_not_known() -> Work {
    Work::NoPr
}

/// `None` for work in the worktree, whose button says what to do, and for what's done, queued or can't be told,
/// whose words say it all.
pub fn sign(standing: Standing) -> Option<Sign> {
    match standing {
        Standing::Conflicts | Standing::ChangesRequested | Standing::ChecksFailed(_) => Some(Sign::Problem),
        Standing::ChecksRunning(_)
        | Standing::Reading
        | Standing::ReviewRequired
        | Standing::Blocked
        | Standing::Checking => Some(Sign::Waiting),
        Standing::Ready => Some(Sign::Ready),
        Standing::NoPullRequest
        | Standing::Merged
        | Standing::Closed
        | Standing::Queued(_)
        | Standing::Uncommitted(_)
        | Standing::Diverged
        | Standing::Behind(_)
        | Standing::Unpushed(_)
        | Standing::Draft
        | Standing::Unknown => None,
    }
}

pub fn mark_row(mark: Mark) -> look::MenuRow {
    let icon = match mark {
        Mark::Read => IconName::MailOpen,
        Mark::Unread => IconName::Mail,
    };
    look::menu_row(format!("Mark as {}", mark.word())).icon(icon)
}

#[cfg(test)]
mod tests {

    use look::{Sign, Signal, Work};
    use protocol::client::chat_lists::Work as ChatWork;
    use protocol::model::{MergeState, PrState, PullRequestSaid, QueueState, SetupStatus, Standing, Summary};

    use super::{chat_signal, sign, work, workspace_signal};

    #[test]
    fn the_workspace_shows_its_agents_work_until_setup_takes_precedence() {
        let mut workspace = protocol::fixtures::workspace_row("w");
        workspace.activity.unread = 1;
        workspace.activity.waiting_for_approval = 1;
        workspace.activity.open_questions = 2;
        workspace.activity.running = 1;
        assert_eq!(workspace_signal(&workspace), Signal::Idle);
        workspace.activity.background = 1;
        assert_eq!(workspace_signal(&workspace), Signal::Background);
        workspace.activity.stopped_short = 1;
        assert_eq!(workspace_signal(&workspace), Signal::Failed);
        workspace.activity.working = 1;
        assert_eq!(workspace_signal(&workspace), Signal::Working);
        workspace.setup = SetupStatus::Running;
        assert_eq!(workspace_signal(&workspace), Signal::SettingUp);
    }

    #[test]
    fn a_chat_shows_its_own_work() {
        for (work, signal) in [
            (ChatWork::Working, Signal::Working),
            (ChatWork::Background, Signal::Background),
            (ChatWork::Failed, Signal::Failed),
            (ChatWork::Idle, Signal::Idle),
            (ChatWork::Unknown, Signal::Idle),
        ] {
            assert_eq!(chat_signal(work), signal);
        }
    }

    #[test]
    fn a_pull_request_is_coloured_by_what_it_is_whatever_is_in_its_way() {
        let open = PullRequestSaid::of(&protocol::fixtures::pull_request(7));
        let with = |change: fn(&mut Summary)| {
            let mut said = open.clone();
            change(&mut said.summary);
            said
        };
        let cases = [
            (with(|_| {}), Work::Open),
            (with(|pr| pr.merge_state = MergeState::Dirty), Work::Open),
            (with(|pr| (pr.is_draft, pr.merge_state) = (true, MergeState::Dirty)), Work::Draft),
            (with(|pr| pr.queue = Some(QueueState::Mergeable)), Work::Queued),
            (with(|pr| pr.state = PrState::Merged), Work::Merged),
            (with(|pr| pr.state = PrState::Closed), Work::Closed),
            (with(|pr| pr.state = PrState::Unknown), Work::Open),
        ];

        let worked: Vec<Work> = cases.iter().map(|(pr, _)| work(Some(pr))).collect();

        assert_eq!(worked, cases.map(|(_, work)| work));
        assert_eq!(work(None), Work::NoPr);
    }

    #[test]
    fn whats_in_the_way_is_a_problem_something_waited_on_or_nothing() {
        let counts = protocol::model::CheckCounts::default();
        let cases = [
            (Standing::Conflicts, Some(Sign::Problem)),
            (Standing::ChangesRequested, Some(Sign::Problem)),
            (Standing::ChecksFailed(counts), Some(Sign::Problem)),
            (Standing::ChecksRunning(counts), Some(Sign::Waiting)),
            (Standing::Reading, Some(Sign::Waiting)),
            (Standing::ReviewRequired, Some(Sign::Waiting)),
            (Standing::Ready, Some(Sign::Ready)),
            (Standing::Uncommitted(1), None),
            (Standing::Draft, None),
            (Standing::Queued(QueueState::Mergeable), None),
            (Standing::Merged, None),
        ];

        let signed = cases.map(|(standing, _)| sign(standing));

        assert_eq!(signed, cases.map(|(_, sign)| sign));
    }
}

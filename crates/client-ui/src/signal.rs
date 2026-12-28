use client_core::marking::Mark;
use client_core::records::WorkspacePullRequest;
use gpui_kit::assets::IconName;
use look::{Sign, Signal, Work};
use protocol::event::TaskKind;
use protocol::model::{Observed, Phase, PullRequestSaid, Session, SessionStatus, SetupStatus, Standing, Workspace};

/// A reply nobody has read isn't on the mark, and neither is a chat waiting on an answer: the name beside it says to
/// look, so the mark shows whatever the agent is doing.
pub fn workspace_signal(workspace: &Workspace, chats: &[Session]) -> Signal {
    if workspace.setup == SetupStatus::Running {
        return Signal::SettingUp;
    }
    let urgency = |signal: &Signal| match signal {
        Signal::Working | Signal::SettingUp => 3,
        Signal::Failed => 2,
        Signal::Background => 1,
        Signal::Idle => 0,
    };
    let open = chats.iter().filter(|chat| chat.is_open());
    open.map(chat_signal).max_by_key(urgency).unwrap_or(Signal::Idle)
}

/// The light sweeps only for the agent's own work: a turn, or a subagent left going. Anything else left going might
/// end by itself or be held open, as an app is, and the agent doesn't say which, so it gets a quieter light, as does
/// work the hub does for it with no turn, such as a follow.
pub fn chat_signal(session: &Session) -> Signal {
    match session.status {
        SessionStatus::Running => Signal::Working,
        SessionStatus::Interrupted => Signal::Failed,
        // Its turn failed, whatever it left going.
        SessionStatus::Idle | SessionStatus::Background if session.turn_failed() => Signal::Failed,
        SessionStatus::Idle if session.has_work_going_on() => Signal::Background,
        SessionStatus::Background if session.background_tasks.iter().any(|task| task.kind == TaskKind::Subagent) => {
            Signal::Working
        }
        SessionStatus::Background => Signal::Background,
        // Waiting on an answer or an approval, the agent holds still, and the chat's name says it needs a look.
        SessionStatus::WaitingApproval | SessionStatus::Idle | SessionStatus::Unknown => Signal::Idle,
    }
}

/// The pull request's work as the hub last said it, however long ago.
pub fn recorded_work(pull_request: &Observed<Option<WorkspacePullRequest<'_>>>) -> Work {
    match pull_request {
        Observed::Current { value } | Observed::AsOf { value, .. } => {
            work(value.as_ref().map(|found| &found.own.pull_request))
        }
        Observed::NotKnown | Observed::Unknown => work_not_known(),
    }
}

/// What it is, as GitHub colours it, whatever's in the way of merging it, which the bar's [`sign`] and words say. So
/// a draft with conflicts is grey, and an open one with failed checks green.
pub fn work(pull_request: Option<&PullRequestSaid>) -> Work {
    let Some(said) = pull_request else { return Work::NoPr };
    match said.summary.phase() {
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
    use client_core::records::WorkspacePullRequest;
    use look::{Sign, Signal, Work};
    use protocol::event::{AgentTask, TaskKind, TurnOutcome};
    use protocol::model::{
        Follow, Local, MergeState, Observed, OwnSummary, PrState, PullRequestSaid, QueueState, Seq, Session,
        SessionStatus, SetupStatus, Standing, Summary, ToldBy, Workspace,
    };

    use super::{chat_signal as chat, recorded_work, sign, work};

    fn workspace(chats: &[Session]) -> Signal {
        super::workspace_signal(&protocol::fixtures::workspace("w"), chats)
    }

    fn session(status: SessionStatus) -> Session {
        Session { status, ..protocol::fixtures::session("s") }
    }

    fn closed(status: SessionStatus) -> Session {
        Session { closed_at_ms: Some(1), ..session(status) }
    }

    fn left_running(kinds: &[TaskKind]) -> Session {
        let task = |kind: &TaskKind| AgentTask::new("t", *kind);
        Session { background_tasks: kinds.iter().map(task).collect(), ..session(SessionStatus::Background) }
    }

    #[test]
    fn the_chat_with_the_most_going_on_speaks_for_the_workspace_wherever_it_is() {
        use SessionStatus::{Idle, Interrupted, Running, WaitingApproval};
        let chats = [session(WaitingApproval), session(Running), session(Idle)];
        assert_eq!(workspace(&chats), Signal::Working);
        let chats = [session(Idle), session(Running), session(Interrupted)];
        assert_eq!(workspace(&chats), Signal::Working);
        let chats = [session(Interrupted), left_running(&[TaskKind::Subagent]), session(Idle)];
        assert_eq!(workspace(&chats), Signal::Working);
        let setting_up = Workspace { setup: SetupStatus::Running, ..protocol::fixtures::workspace("w") };
        assert_eq!(super::workspace_signal(&setting_up, &chats), Signal::SettingUp, "until it's set up");
    }

    #[test]
    fn a_turn_that_failed_stops_the_chat_short_over_what_it_left_going_until_a_turn_starts() {
        let failed = |chat: Session| Session { reply_outcome: Some(TurnOutcome::Error), ..chat };

        assert_eq!(chat(&failed(session(SessionStatus::Idle))), Signal::Failed);
        assert_eq!(chat(&failed(left_running(&[TaskKind::Subagent]))), Signal::Failed);
        assert_eq!(chat(&failed(session(SessionStatus::Running))), Signal::Working, "a turn started since");
        let stopped = Session { reply_outcome: Some(TurnOutcome::Cancelled), ..session(SessionStatus::Idle) };
        assert_eq!(chat(&stopped), Signal::Idle, "the person stopped it");
        assert_eq!(
            workspace(&[left_running(&[TaskKind::Command]), failed(session(SessionStatus::Idle))]),
            Signal::Failed
        );
    }

    #[test]
    fn a_chat_that_stopped_short_shows_over_one_that_only_left_something_running() {
        let chats = [left_running(&[TaskKind::Command]), session(SessionStatus::Interrupted)];
        assert_eq!(workspace(&chats), Signal::Failed);
        let chats = [session(SessionStatus::Idle), left_running(&[TaskKind::Monitor])];
        assert_eq!(workspace(&chats), Signal::Background);
    }

    #[test]
    fn a_closed_chat_doesnt_count() {
        use SessionStatus::{Idle, Running};
        assert_eq!(workspace(&[closed(Running), session(Idle)]), Signal::Idle);
        assert_eq!(workspace(&[closed(Running)]), Signal::Idle);
        assert_eq!(workspace(&[]), Signal::Idle);
    }

    #[test]
    fn the_light_sweeps_only_for_the_agents_own_work() {
        use SessionStatus::Idle;
        assert_eq!(chat(&session(SessionStatus::Running)), Signal::Working);
        assert_eq!(chat(&left_running(&[TaskKind::Command, TaskKind::Subagent])), Signal::Working);
        assert_eq!(chat(&left_running(&[TaskKind::Command])), Signal::Background);
        assert_eq!(chat(&left_running(&[TaskKind::Monitor])), Signal::Background);
        // To the person, a wait on the pull request is work in the background like any other.
        assert_eq!(chat(&left_running(&[TaskKind::Wait])), Signal::Background);
        let follow = |told_by| Follow { told_by, ..protocol::fixtures::pull_request_wait("f") };
        let following = Session { follows: vec![follow(ToldBy::Prompt)], ..session(Idle) };
        assert_eq!(chat(&following), Signal::Background, "a follow can send news even with the agent idle");
        let failed = Session { reply_outcome: Some(TurnOutcome::Error), ..following };
        assert_eq!(chat(&failed), Signal::Failed, "its turn failed, whatever it follows");
        let waiting = Session { follows: vec![follow(ToldBy::Task)], ..session(Idle) };
        assert_eq!(
            chat(&waiting),
            Signal::Background,
            "a wait the hub still keeps, whose task the agent no longer has"
        );
    }

    #[test]
    fn a_chat_waiting_on_the_person_holds_its_mark_still_since_its_name_says_so() {
        assert_eq!(chat(&session(SessionStatus::WaitingApproval)), Signal::Idle);
    }

    #[test]
    fn a_reply_nobody_has_read_leaves_the_mark_as_it_is() {
        let unread = |chat: Session| Session { reply_seq: Seq::new(2), read_seq: Seq::new(1), ..chat };
        for chat_of in [|| session(SessionStatus::Idle), || left_running(&[TaskKind::Command])] {
            assert!(unread(chat_of()).unread());
            assert_eq!(chat(&unread(chat_of())), chat(&chat_of()));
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
    fn a_mark_is_coloured_by_what_the_hub_said_and_as_none_until_it_has() {
        let said = PullRequestSaid::of(&protocol::fixtures::pull_request(7));
        let own = OwnSummary { pull_request: said, local: Local::default() };
        let found = Some(WorkspacePullRequest { own: &own, detail: Observed::NotKnown });
        let cases = [
            (Observed::Current { value: found.clone() }, Work::Open),
            (Observed::AsOf { value: found, as_of_ms: 1 }, Work::Open),
            (Observed::Current { value: None }, Work::NoPr),
            (Observed::NotKnown, Work::NoPr),
            (Observed::Unknown, Work::NoPr),
        ];

        let worked = cases.each_ref().map(|(pull_request, _)| recorded_work(pull_request));

        assert_eq!(worked, cases.map(|(_, work)| work));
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

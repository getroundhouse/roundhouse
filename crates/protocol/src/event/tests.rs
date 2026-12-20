use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::{
    AgentRunState, AgentTask, ApprovalChange, EndedTask, EventBody, ExitReason, LinkedImage, TaskKind, TaskOutcome,
};
use crate::capability::turns::OwnTurn;
use crate::model::{EndedWait, FollowEnd, FollowEnded, FollowUntil, Watching};

#[test]
fn what_runs_in_the_background_is_the_newest_list_until_the_agent_starts_or_exits() {
    let task = AgentTask::new("t", TaskKind::Command);
    let listed = EventBody::AgentTasks { tasks: vec![task.clone()], stopped: Vec::new() };
    let started = EventBody::AgentStarted {
        login: None,
        pid: 1,
        resumed: true,
        build: None,
        previous_build: None,
        capabilities: None,
    };
    let exited =
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: None, signal: None, stderr_tail: vec![] };
    let idle = EventBody::AgentState { state: AgentRunState::Idle };

    assert_eq!(listed.sets_background(), Some([task].as_slice()));
    assert_eq!(started.sets_background(), Some([].as_slice()));
    assert_eq!(exited.sets_background(), Some([].as_slice()));
    assert_eq!(idle.sets_background(), None);
    assert_eq!(crate::fixtures::turn_ended(super::TurnOutcome::Success).sets_background(), None);
}

#[test]
fn only_a_request_opens_an_approval_and_only_its_resolution_closes_it() {
    let request = crate::fixtures::approval_request("a", crate::fixtures::to_run("ls"));
    let asked = EventBody::from(request.clone());
    let cancelled = EventBody::ApprovalResolved { approval_id: "a".into(), decision: None, by_setting: false };
    let exited =
        EventBody::AgentExited { reason: ExitReason::Unexpected, code: None, signal: None, stderr_tail: vec![] };
    let id = "a".into();

    assert_eq!(asked.approval_change(), Some(ApprovalChange::Opens { approval_id: &id, request: &request.request }));
    assert_eq!(cancelled.approval_change(), Some(ApprovalChange::Closes(&id)));
    assert_eq!(cancelled.approval_change().map(|change| change.approval_id().clone()), Some(id));
    assert_eq!(exited.approval_change(), None);
    assert_eq!(crate::fixtures::turn_ended(super::TurnOutcome::Success).approval_change(), None);
}

fn wait() -> impl Strategy<Value = EndedWait> {
    let how =
        prop::sample::select(vec![FollowEnd::ChecksPassed, FollowEnd::ChecksFailed, FollowEnd::CalledOffByPerson]);
    let until = prop::sample::select(vec![FollowUntil::AllChecks, FollowUntil::RequiredChecks, FollowUntil::Merged]);
    let numbers = prop::collection::vec(1..2000_u64, 1..4);
    (numbers, until, any::<bool>(), prop::option::of((0..10_i64, how))).prop_map(
        |(numbers, until, on_the_branch, ended)| EndedWait {
            id: "w".into(),
            watching: if on_the_branch {
                Watching::Branch { number: numbers[0], until }
            } else {
                Watching::PullRequests { numbers, until }
            },
            ended: ended.map(|(at_ms, how)| FollowEnded { at_ms, how }),
        },
    )
}

fn ended_task() -> impl Strategy<Value = EndedTask> {
    let kind = prop::sample::select(vec![TaskKind::Subagent, TaskKind::Monitor, TaskKind::Wait, TaskKind::Command]);
    let outcome = prop::sample::select(vec![TaskOutcome::Finished, TaskOutcome::Failed, TaskOutcome::Stopped]);
    let words = prop::option::of("[a-z ]{0,12}");
    let of = (words.clone(), words.clone(), prop::option::of("a[0-9]{1,3}"));
    (kind, of, prop::option::of("toolu_[0-9]{1,3}"), outcome, prop::option::of(wait())).prop_map(
        |(kind, (description, command, part_of), call, outcome, wait)| EndedTask {
            task: AgentTask {
                description,
                command,
                call: call.map(Into::into),
                part_of: part_of.map(Into::into),
                ..AgentTask::new("t", kind)
            },
            outcome,
            wait,
        },
    )
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    #[test]
    fn a_turn_the_agent_started_by_itself_reads_back_as_itself(ended in prop::collection::vec(ended_task(), 0..4)) {
        let own = EventBody::OwnTurn(OwnTurn::TaskEnded { ended });

        let json = serde_json::to_string(&own).unwrap();

        prop_assert_eq!(serde_json::from_str::<EventBody>(&json).unwrap(), own);
    }
}

#[test]
fn an_image_in_the_worktree_is_named_by_its_path_however_it_was_written() {
    assert_eq!(LinkedImage::path("docs/shot.png").as_deref(), Some("docs/shot.png"));
    assert_eq!(LinkedImage::path("/work/repo/shot.png").as_deref(), Some("/work/repo/shot.png"));
    assert_eq!(LinkedImage::path("file:///work/repo/a%20shot.png").as_deref(), Some("/work/repo/a shot.png"));
    assert_eq!(LinkedImage::path("file://localhost/tmp/a.png").as_deref(), Some("/tmp/a.png"));
    assert_eq!(LinkedImage::path("file:///D:/shots/a.png").as_deref(), Some("D:/shots/a.png"));
    assert_eq!(LinkedImage::path("100%.png").as_deref(), Some("100%.png"), "a % that escapes nothing stays");
    assert_eq!(
        LinkedImage::path("%FF.png").as_deref(),
        Some("%FF.png"),
        "so does one that isn't text once it's decoded"
    );
}

#[test]
fn an_image_on_the_web_or_written_into_the_text_isnt_read_from_the_worktree() {
    assert_eq!(LinkedImage::path("https://example.com/shot.png"), None);
    assert_eq!(LinkedImage::path("data:image/png;base64,R0lGODlh"), None);
    assert_eq!(LinkedImage::path(""), None);
    assert_eq!(LinkedImage::path("//example.com/shot.png"), None);
    assert_eq!(LinkedImage::path("file://elsewhere/shot.png"), None);
}

#[cfg(feature = "markdown")]
#[test]
fn a_text_the_parser_panics_on_points_to_no_image() {
    assert_eq!(LinkedImage::addresses("![The board](shot.png)\n\na\n===\n---\nb\n==="), Vec::<String>::new());
}

#[cfg(feature = "markdown")]
#[test]
fn images_are_found_as_markdown_draws_them() {
    let of = LinkedImage::addresses;
    assert_eq!(of("![a](one.png) then ![b](two.png) and ![a](one.png)"), ["one.png", "two.png"]);
    assert_eq!(of("![The board][board]\n\n[board]: docs/board.png"), ["docs/board.png"]);
    assert_eq!(of("![a](<a shot.png>)"), ["a shot.png"], "an address in brackets can have spaces");
    assert_eq!(of("`![a](code.png)`\n\n```\n![b](fenced.png)\n```"), Vec::<String>::new(), "code isn't drawn");
    assert_eq!(of("[a link](page.png)"), Vec::<String>::new(), "a link isn't an image");
    assert_eq!(of("It costs $5 ![a](one.png) or $10"), ["one.png"], "dollars aren't math");
}

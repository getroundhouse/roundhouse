use super::*;
use crate::fixtures::{checked, pull_request};
use crate::model::{PrState, QueueState};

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
    let (queued, merged) = (with(&|pr| pr.queue = Some(QueueState::Queued)), with(&|pr| pr.state = PrState::Merged));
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
        told_by: ToldBy::Prompt,
        of: FollowOf::PullRequests(PullRequestFollow { number: 12, until: FollowUntil::Checks, watch: None }),
    };
    let json = serde_json::to_string(&follow).unwrap();

    assert_eq!(serde_json::from_str::<Follow>(&json).unwrap(), follow);
    let newer: FollowEnd = serde_json::from_str(r#""reverted""#).unwrap();
    let until: FollowUntil = serde_json::from_str(r#""review""#).unwrap();
    let told_by: ToldBy = serde_json::from_str(r#""a_monitor""#).unwrap();
    assert_eq!((newer, until, told_by), (FollowEnd::Unknown, FollowUntil::Unknown, ToldBy::Unknown));
}

use protocol::client::listed::ReferenceObservations;
use protocol::client::workspaces::WorkspaceDetail;
use protocol::fixtures;
use protocol::model::{
    GithubRepositoryName, IssueNumber, Observation, Observed, OwnPullRequest, OwnPullRequestDetail, OwnPullRequestSaid,
    OwnSummary, PullRequestDetail, ReferenceAsk, ReferenceSaid, Rev,
};

use crate::records::HubRecords;

fn twelve() -> ReferenceAsk {
    ReferenceAsk {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(12).unwrap(),
    }
}

#[test]
fn the_detail_goes_with_the_summary_only_at_its_head() {
    let mut held = HubRecords::default();
    let mut own = OwnPullRequest { pull_request: fixtures::pull_request(7), local: protocol::model::Local::default() };
    own.pull_request.summary.said.head = "head-8".into();

    let detail = |head: &str| {
        let mut pr = fixtures::pull_request(7);
        pr.summary.said.head = head.into();
        WorkspaceDetail {
            summary: Observed::Current { value: OwnPullRequestSaid { pull_request: Some(OwnSummary::of(&own)) } },
            pull_request: Observed::Current {
                value: OwnPullRequestDetail { pull_request: Some(PullRequestDetail::of(&pr)) },
            },
            ..fixtures::workspace("w").into()
        }
    };
    let read = |held: &HubRecords| {
        let snapshot = held.snapshot();
        let Observed::Current { value: Some(own) } = snapshot.workspace_pull_request(&"w".into()) else { panic!() };
        matches!(own.detail, Observed::Current { value } if value.checks.is_some() && value.stack.is_some())
    };
    held.apply_detail(detail("head-7").into());
    assert!(!read(&held));
    held.apply_detail(detail("head-8").into());
    assert!(read(&held));
}

/// A view learns of a change without comparing what the hub says, and only of the chip it changed.
#[test]
fn a_view_tells_which_chip_changed_since_it_last_looked() {
    let mut holding = HubRecords::default();
    let said = |rev: u64| Observation::Reference {
        reference: twelve(),
        said: Observed::Current { value: ReferenceSaid::Missing },
        rev: Rev::new(rev),
    };
    let thirteen = ReferenceAsk { number: IssueNumber::try_from(13).unwrap(), ..twelve() };
    let before = holding.snapshot();

    holding.apply_reference_list(ReferenceObservations {
        reference: twelve(),
        observations: vec![said(7)],
        rev: Rev::new(7),
    });

    let after = holding.snapshot();
    let changes = after.changes_since(&before);
    assert_eq!((changes.reference_said(&twelve()), changes.reference_said(&thirteen)), (true, false));

    holding.apply_notice(protocol::client::HubNotice::Observation(said(7)));

    assert!(!holding.snapshot().changes_since(&after).reference_said(&twelve()), "the same again");
}

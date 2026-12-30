use protocol::client::HubNotice;
use protocol::model::{
    Checks, Local, Observation, ObservationKey, Observed, OwnPullRequestDetail, OwnPullRequestSaid, OwnSummary,
    PullRequestDetail, PullRequestSaid, Rev,
};

use crate::keeps_its_form;

#[test]
fn a_workspace_s_pull_request_keeps_its_form_where_its_branch_has_none() {
    let none = OwnPullRequestSaid { pull_request: None };

    keeps_its_form(
        &HubNotice::Observation(Observation::WorkspacePullRequest {
            workspace_id: "w".into(),
            pull_request: Observed::AsOf { value: none, as_of_ms: 1_000 },
            rev: Rev::new(5),
        }),
        concat!(
            r#"{"notice":"observation","kind":"workspace_pull_request","workspace_id":"w","#,
            r#""pull_request":{"freshness":"as_of","value":{},"as_of_ms":1000},"rev":5}"#
        ),
    );
    keeps_its_form(
        &HubNotice::ObservationRemoved {
            observation: ObservationKey::WorkspacePullRequest { workspace_id: "w".into() },
            rev: Rev::new(6),
        },
        r#"{"notice":"observation_removed","observation":{"kind":"workspace_pull_request","workspace_id":"w"},"rev":6}"#,
    );
}

#[test]
fn a_workspace_s_pull_request_s_detail_keeps_its_form() {
    let detail = PullRequestDetail {
        repository: protocol::model::GithubRepositoryName::named("o/r"),
        number: protocol::model::PullRequestNumber::try_from(7).unwrap(),
        head: "head-7".into(),
        checks: Some(Checks { revision: None, requirements_known: true, checks: Vec::new() }),
        history: None,
        stack: None,
    };

    keeps_its_form(
        &HubNotice::Observation(Observation::WorkspacePullRequestDetail {
            workspace_id: "w".into(),
            detail: Observed::Current { value: OwnPullRequestDetail { pull_request: Some(detail) } },
            rev: Rev::new(5),
        }),
        concat!(
            r#"{"notice":"observation","kind":"workspace_pull_request_detail","workspace_id":"w","detail":"#,
            r#"{"freshness":"current","value":{"pull_request":{"repository":"o/r","number":7,"head":"head-7","#,
            r#""checks":{"revision":null,"requirements_known":true,"checks":[]}}}},"rev":5}"#
        ),
    );
    keeps_its_form(
        &HubNotice::Observation(Observation::WorkspaceRepositoryUnseen {
            workspace_id: "w".into(),
            unseen: Observed::Current { value: None },
            rev: Rev::new(6),
        }),
        concat!(
            r#"{"notice":"observation","kind":"workspace_repository_unseen","workspace_id":"w","#,
            r#""unseen":{"freshness":"current","value":null},"rev":6}"#
        ),
    );
}

#[test]
fn a_workspace_s_pull_request_found_keeps_its_form() {
    let (said, summary) = pull_request_said();
    let local = Local { uncommitted: 2, ahead: 1, behind: 0 };
    let found = OwnPullRequestSaid { pull_request: Some(OwnSummary { pull_request: said, local }) };

    keeps_its_form(
        &HubNotice::Observation(Observation::WorkspacePullRequest {
            workspace_id: "w".into(),
            pull_request: Observed::Current { value: found },
            rev: Rev::new(5),
        }),
        &[
            r#"{"notice":"observation","kind":"workspace_pull_request","workspace_id":"w","#,
            r#""pull_request":{"freshness":"current","value":{"pull_request":{"pull_request":{"#,
            summary,
            r#"},"local":{"uncommitted":2,"ahead":1,"behind":0}}}},"rev":5}"#,
        ]
        .concat(),
    );
}

pub(crate) fn pull_request_said() -> (PullRequestSaid, &'static str) {
    let pull_request = protocol::fixtures::pull_request(7);
    let said = PullRequestSaid {
        repository: pull_request.repository,
        number: pull_request.number,
        summary: pull_request.summary.said,
    };
    let fields = concat!(
        r#""repository":"example/project","number":7,"summary":{"about":{"#,
        r#""url":"https://github.com/example/project/pull/7","title":"Change 7","opened_at_ms":1,"comments":0,"#,
        r#""labels":[],"body":""},"state":"OPEN","is_draft":false,"review":"","merge_state":"CLEAN","#,
        r#""mergeable":"mergeable","base_branch":"main","head":"head-7","base":"base","added":0,"removed":0}"#
    );
    (said, fields)
}

#[test]
fn both_peers_see_the_failed_check_when_only_one_knows_why_it_failed() {
    use protocol::model::{CheckFailure, CheckState, ObservedCheck};

    #[rrpc::message]
    struct EarlierCheck {
        #[n(1)]
        name: String,
        #[n(2)]
        source: String,
        #[n(3)]
        url: Option<String>,
        #[n(4)]
        state: CheckState,
        #[n(5)]
        required: bool,
    }

    let check = ObservedCheck {
        name: "test".into(),
        source: "app:1".into(),
        url: None,
        state: CheckState::Failed,
        required: true,
        failure: Some(CheckFailure::TimedOut),
    };
    keeps_its_form(
        &check,
        r#"{"name":"test","source":"app:1","url":null,"state":"failed","required":true,"failure":"timed_out"}"#,
    );
    let earlier: EarlierCheck = rrpc::decode(&rrpc::encode(&check).unwrap()).unwrap();
    assert_eq!(earlier.state, CheckState::Failed);
    let read: ObservedCheck = rrpc::decode(&rrpc::encode(&earlier).unwrap()).unwrap();
    assert_eq!(read.failure_reason(), Some(CheckFailure::Unknown));
    keeps_its_form(&read, r#"{"name":"test","source":"app:1","url":null,"state":"failed","required":true}"#);
}

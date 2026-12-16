use protocol::client::listed::{Listed, SessionRecords, WorkspaceObservations};
use protocol::client::subscriptions::{LogFrom, Refused, Subject, Subscribe, Subscribed, Subscription};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubFrame};
use protocol::frame;
use protocol::model::{
    GithubRepositoryName, IssueNumber, LineCounts, Observation, Observed, Place, Records, ReferenceAsk, Rev, Seq,
};

use super::keeps_its_form;

fn start(subscription_id: u64, subject: Subject) -> Subscription {
    Subscription::new(subscription_id, subject)
}

#[test]
fn subscribing_at_every_level_keeps_its_form() {
    let reference =
        ReferenceAsk { repository: GithubRepositoryName::named("o/r"), number: IssueNumber::try_from(41).unwrap() };
    let subscribe = Subscribe {
        stop: vec![1, 2],
        start: vec![
            start(3, Subject::Hub),
            start(4, Subject::Workspace { id: "w".into() }),
            start(5, Subject::Session { id: "s".into(), from: None }),
            start(6, Subject::Session { id: "s".into(), from: Some(LogFrom::Seq { seq: Seq::new(12) }) }),
            start(
                7,
                Subject::Session {
                    id: "s".into(),
                    from: Some(LogFrom::Place { subagent: Some("a".into()), place: Place::new(3) }),
                },
            ),
            start(
                8,
                Subject::Session {
                    id: "s".into(),
                    from: Some(LogFrom::Place { subagent: None, place: Place::new(4) }),
                },
            ),
            start(9, Subject::Terminal { id: "t".into() }),
            start(10, Subject::Reference { reference }),
            start(11, Subject::Proposal { id: "p".into() }),
        ],
    };

    keeps_its_form(
        &ClientRequest::Subscribe(subscribe),
        concat!(
            r#"{"method":"subscribe","stop":[1,2],"start":["#,
            r#"{"subscription_id":3,"level":"hub"},"#,
            r#"{"subscription_id":4,"level":"workspace","id":"w"},"#,
            r#"{"subscription_id":5,"level":"session","id":"s"},"#,
            r#"{"subscription_id":6,"level":"session","id":"s","from":{"by":"seq","seq":12}},"#,
            r#"{"subscription_id":7,"level":"session","id":"s","from":{"by":"place","subagent":"a","place":3}},"#,
            r#"{"subscription_id":8,"level":"session","id":"s","from":{"by":"place","place":4}},"#,
            r#"{"subscription_id":9,"level":"terminal","id":"t"},"#,
            r#"{"subscription_id":10,"level":"reference","reference":{"repository":"o/r","number":41}},"#,
            r#"{"subscription_id":11,"level":"proposal","id":"p"}]}"#
        ),
    );
    keeps_its_form(&ClientRequest::Subscribe(Subscribe::default()), r#"{"method":"subscribe"}"#);
}

/// A start with a level or a place this build doesn't know reads as unknown, so the hub can refuse that one start and
/// make the rest.
#[test]
fn a_level_or_a_place_from_a_newer_client_reads_as_unknown() {
    let line = concat!(
        r#"{"method":"subscribe","start":[{"subscription_id":1,"level":"galaxy","id":"g"},"#,
        r#"{"subscription_id":2,"level":"session","id":"s","from":{"by":"timestamp","at_ms":1}}]}"#
    );

    let Ok(ClientRequest::Subscribe(Subscribe { start: starts, .. })) = frame::decode::<ClientRequest>(line.as_bytes())
    else {
        panic!("{line}")
    };

    let unknown_place = Subject::Session { id: "s".into(), from: Some(LogFrom::Unknown) };
    assert_eq!(starts, [start(1, Subject::Unknown), start(2, unknown_place)]);
}

#[test]
fn the_reply_says_which_starts_were_refused() {
    let refused = Refused { subscription_id: 4, error: ApiError::new(ErrorCode::NotFound, "no workspace w") };

    keeps_its_form(
        &ClientResponse::Subscribed(Subscribed { refused: vec![refused] }),
        r#"{"result":"subscribed","refused":[{"subscription_id":4,"error":{"code":"not_found","message":"no workspace w"}}]}"#,
    );
    keeps_its_form(&ClientResponse::Subscribed(Subscribed::default()), r#"{"result":"subscribed"}"#);
}

#[test]
fn where_each_level_stands_keeps_its_form() {
    let hub = Listed::Hub(Box::new(Records { rev: Rev::new(9), ..Records::default() }));
    let session = Listed::Session(SessionRecords {
        session_id: "s".into(),
        subagents: Vec::new(),
        proposals: Vec::new(),
        open_questions: Vec::new(),
        replies_heard: Vec::new(),
        observations: Vec::new(),
        rev: Rev::new(10),
    });

    keeps_its_form(
        &HubFrame::Listed { subscription_id: 3, listed: hub },
        concat!(
            r#"{"frame":"listed","subscription_id":3,"listed":{"level":"hub","repos":[],"workspaces":[],"sessions":[],"#,
            r#""comments":[],"hub_settings":null,"accounts":[],"new_workspace_draft":null,"github_accounts":[],"#,
            r#""github_sign_ins":[],"github_apps":[],"rev":9}}"#
        ),
    );
    keeps_its_form(
        &HubFrame::Listed { subscription_id: 5, listed: session },
        concat!(
            r#"{"frame":"listed","subscription_id":5,"listed":{"level":"session","session_id":"s","subagents":[],"#,
            r#""proposals":[],"replies_heard":[],"rev":10}}"#
        ),
    );
    keeps_its_form(
        &HubFrame::Listed { subscription_id: 4, listed: Listed::Workspace(workspace_listed()) },
        concat!(
            r#"{"frame":"listed","subscription_id":4,"listed":{"level":"workspace","workspace_id":"w","#,
            r#""observations":[{"kind":"workspace_lines","workspace_id":"w","lines":{"freshness":"not_known"},"#,
            r#""rev":3}],"rev":11}}"#
        ),
    );
    let newer =
        frame::decode::<HubFrame>(br#"{"frame":"listed","subscription_id":4,"listed":{"level":"galaxy","rev":1}}"#);
    assert_eq!(newer.unwrap(), HubFrame::Listed { subscription_id: 4, listed: Listed::Unknown });
}

#[test]
fn a_proposal_chip_reads_a_summary_or_a_confirmed_absence() {
    use protocol::client::listed::{ProposalListing, ProposalStanding, ProposalSummary};
    let frame = |summary| HubFrame::Listed {
        subscription_id: 11,
        listed: Listed::Proposal(ProposalListing { id: "p".into(), summary, rev: Rev::new(7) }),
    };
    let summary =
        ProposalSummary { session_id: "s".into(), title: "Signals".into(), standing: ProposalStanding::Waiting };
    keeps_its_form(
        &frame(Some(summary)),
        concat!(
            r#"{"frame":"listed","subscription_id":11,"listed":{"level":"proposal","id":"p","#,
            r#""summary":{"session_id":"s","title":"Signals","standing":"waiting"},"rev":7}}"#
        ),
    );
    keeps_its_form(
        &frame(None),
        r#"{"frame":"listed","subscription_id":11,"listed":{"level":"proposal","id":"p","summary":null,"rev":7}}"#,
    );
}

fn workspace_listed() -> WorkspaceObservations {
    let lines = Observed::<LineCounts>::NotKnown;
    let observation = Observation::WorkspaceLines { workspace_id: "w".into(), lines, rev: Rev::new(3) };
    WorkspaceObservations { workspace_id: "w".into(), observations: vec![observation], rev: Rev::new(11) }
}

#[test]
fn a_provider_and_its_declaration_keep_their_form_on_the_hub_feed() {
    use protocol::client::HubNotice;
    use protocol::model::{ConfiguredProvider, ProviderDeclaration, ProviderStatus};
    use protocol::provider::{Capabilities, WorkerEnvironment};

    let provider = ConfiguredProvider {
        settings: None,
        kind: None,
        name: "cloud".into(),
        is_default: true,
        status: ProviderStatus::Connected,
        rev: Rev::new(3),
    };
    keeps_its_form(
        &HubNotice::Provider(provider),
        r#"{"notice":"provider","name":"cloud","is_default":true,"status":"connected","rev":3}"#,
    );
    let value = ProviderDeclaration {
        info: None,
        capabilities: Capabilities::default(),
        environment: WorkerEnvironment::default(),
    };
    let declaration = Observation::ProviderDeclared {
        name: "cloud".into(),
        declaration: Observed::Current { value },
        rev: Rev::new(2),
    };
    keeps_its_form(
        &HubNotice::Observation(declaration),
        concat!(
            r#"{"notice":"observation","kind":"provider_declared","name":"cloud","declaration":{"freshness":"current","#,
            r#""value":{"capabilities":{"targets":[],"features":[]},"environment":{"filesystem":"separate","clones":"ephemeral"}}},"rev":2}"#
        ),
    );
}

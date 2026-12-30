use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Refused, Subject, Subscribe, Subscribed, Subscription};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubFrame};
use protocol::frame;
use protocol::model::{GithubRepositoryName, IssueNumber, Observation, Observed, Records, ReferenceAsk, Rev};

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
fn unknown_and_retired_levels_read_as_unknown() {
    let line = concat!(
        r#"{"method":"subscribe","start":[{"subscription_id":1,"level":"galaxy","id":"g"},"#,
        r#"{"subscription_id":2,"level":"workspace","id":"w"},"#,
        r#"{"subscription_id":3,"level":"session","id":"s","from":{"by":"timestamp","at_ms":1}}]}"#
    );

    let Ok(ClientRequest::Subscribe(Subscribe { start: starts, .. })) = frame::decode::<ClientRequest>(line.as_bytes())
    else {
        panic!("{line}")
    };

    assert_eq!(starts, [start(1, Subject::Unknown), start(2, Subject::Unknown), start(3, Subject::Unknown)]);
}

#[test]
fn the_reply_says_which_starts_were_refused() {
    let refused = Refused { subscription_id: 4, error: ApiError::new(ErrorCode::NotFound, "no terminal t") };

    keeps_its_form(
        &ClientResponse::Subscribed(Subscribed { refused: vec![refused] }),
        r#"{"result":"subscribed","refused":[{"subscription_id":4,"error":{"code":"not_found","message":"no terminal t"}}]}"#,
    );
    keeps_its_form(&ClientResponse::Subscribed(Subscribed::default()), r#"{"result":"subscribed"}"#);
}

#[test]
fn where_each_level_stands_keeps_its_form() {
    let hub = Listed::Hub(Box::new(Records { rev: Rev::new(9), ..Records::default() }));

    keeps_its_form(
        &HubFrame::Listed { subscription_id: 3, listed: hub },
        concat!(
            r#"{"frame":"listed","subscription_id":3,"listed":{"level":"hub","repos":[],"#,
            r#""hub_settings":null,"accounts":[],"new_workspace_draft":null,"github_accounts":[],"#,
            r#""github_sign_ins":[],"github_apps":[],"rev":9}}"#
        ),
    );
    let retired = frame::decode::<HubFrame>(br#"{"frame":"listed","subscription_id":4,"listed":{"level":"workspace","workspace_id":"w","observations":[],"rev":11}}"#);
    assert_eq!(retired.unwrap(), HubFrame::Listed { subscription_id: 4, listed: Listed::Unknown });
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
    let summary = ProposalSummary { chat_id: "s".into(), title: "Signals".into(), standing: ProposalStanding::Waiting };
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

use protocol::client::admin::HubStatus;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Refused, Subject, Subscribe, Subscribed};
use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientResponse, ErrorCode, HubFrame, ReplyOutcome, Request};

use super::given::{ok, start};
use crate::hub::tests::hub_in;
use crate::hub::{Followed, TerminalWorker};
use crate::server::tests::Connection;

/// A start whose ID a stop in the same request lets go of is made.
#[tokio::test]
async fn a_start_sent_again_changes_nothing_and_one_under_a_taken_id_is_refused_alone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut one = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;
    let follows = || Subscribe { stop: Vec::new(), start: vec![start(1, Subject::Hub)] };
    let proposal = || Subject::Proposal { id: "p".into() };
    let taken = Subscribe { stop: Vec::new(), start: vec![start(1, proposal()), start(2, Subject::Hub)] };
    let stopped_first = Subscribe { stop: vec![2], start: vec![start(2, proposal())] };

    let first = ok(&mut one, 1, follows()).await;
    let again = ok(&mut one, 2, follows()).await;
    let ClientResponse::Subscribed(Subscribed { refused }) = ok(&mut one, 3, taken).await else { panic!() };
    let listed = |sent: &[HubFrame]| sent.iter().filter(|frame| matches!(frame, HubFrame::Listed { .. })).count();
    one.until("both hub lists", |sent| listed(sent) >= 2).await;
    let replaced = ok(&mut one, 4, stopped_first).await;
    one.until("the replacement list", |sent| listed(sent) >= 3).await;

    assert_eq!((&first, &again), (&ClientResponse::Subscribed(Subscribed::default()), &first));
    assert_eq!(
        refused.iter().map(|refused| (refused.subscription_id, refused.error.code)).collect::<Vec<_>>(),
        [(1, ErrorCode::InvalidRequest)]
    );
    assert_eq!(replaced, first);
    let mut hubs = Vec::new();
    let mut proposals = Vec::new();
    for frame in &one.sent {
        let HubFrame::Listed { subscription_id, listed } = frame else { panic!("unexpected frame {frame:?}") };
        match listed {
            Listed::Hub(_) => hubs.push(*subscription_id),
            Listed::Proposal(_) => proposals.push(*subscription_id),
            Listed::Reference(_) | Listed::Unknown => panic!("unexpected list {listed:?}"),
        }
    }
    hubs.sort_unstable();
    assert_eq!(hubs, [1, 2]);
    assert_eq!(proposals, [2]);
    assert!(hub.followed(&Followed::Proposal("p".into())));
}

/// An issue or a pull request past the most one connection may follow is refused too.
#[tokio::test]
async fn what_the_hub_doesnt_know_or_have_is_refused_and_the_rest_are_made() {
    use protocol::client::github::MOST_REFERENCES_SHOWN;
    use protocol::model::{GithubRepositoryName, IssueNumber, ReferenceAsk};

    let dir = tempfile::tempdir().unwrap();
    let given = TerminalWorker::with_terminal(dir.path()).await;
    let mut one = Connection::greeted(&given.hub, CLIENT_PROTOCOL_VERSION).await;
    let mut starts = vec![
        start(1, Subject::Unknown),
        start(5, Subject::Terminal { id: "nowhere".into() }),
        start(6, Subject::Terminal { id: "t".into() }),
    ];
    let chip = |number: u64| {
        let reference = ReferenceAsk {
            repository: GithubRepositoryName::named("example/project"),
            number: IssueNumber::try_from(number).unwrap(),
        };
        // Read as observations, which only lists them, rather than starting a read of GitHub's for each.
        start(6 + number, Subject::Reference { reference })
    };
    let past_the_most = 6 + u64::try_from(MOST_REFERENCES_SHOWN).unwrap() + 1;
    starts.extend((1..=past_the_most - 6).map(chip));

    let ClientResponse::Subscribed(Subscribed { refused }) =
        ok(&mut one, 1, Subscribe { stop: Vec::new(), start: starts }).await
    else {
        panic!()
    };

    let refused: Vec<_> =
        refused.iter().map(|Refused { subscription_id, error }| (*subscription_id, error.code)).collect();
    let (unsupported, not_found) = (ErrorCode::Unsupported, ErrorCode::NotFound);
    let invalid = ErrorCode::InvalidRequest;
    assert_eq!(refused, [(1, unsupported), (5, not_found), (past_the_most, invalid)]);
    assert!(given.hub.followed(&Followed::Terminal("t".into())));
}

#[tokio::test]
async fn a_stop_sent_straight_after_its_start_leaves_nothing_followed() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut one = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;
    let started = Subscribe { stop: Vec::new(), start: vec![start(1, Subject::Hub)] };

    for _ in 0..20 {
        one.write(1, &started.clone().into_request()).await;
        one.write(2, &Subscribe { stop: vec![1], start: Vec::new() }.into_request()).await;
        one.reply_to(1).await;
        one.reply_to(2).await;

        assert!(!hub.followed(&Followed::Hub));
    }
}

#[tokio::test]
async fn a_subscribe_whose_start_waits_holds_back_no_other_kind_of_request() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut one = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;
    let changing = hub.holding_observations().await;
    let start = start(1, Subject::Hub);

    one.write(1, &Subscribe { stop: Vec::new(), start: vec![start] }.into_request()).await;
    let status = one.reply(2, &HubStatus.into_request()).await;

    assert!(matches!(status, ReplyOutcome::Response(ClientResponse::HubStatus(_))), "{status:?}");
    let subscribed = |frame: &HubFrame| matches!(frame, HubFrame::Reply { id: 1, .. } | HubFrame::Listed { .. });
    assert!(!one.sent.iter().any(subscribed), "the start waits for its list: {:?}", one.sent);
    drop(changing);
    let started = one.reply_to(1).await;
    assert_eq!(started, ReplyOutcome::Response(ClientResponse::Subscribed(Subscribed::default())));
    one.until("the hub list", |sent| {
        sent.iter().any(|frame| matches!(frame, HubFrame::Listed { listed: Listed::Hub(_), .. }))
    })
    .await;
}

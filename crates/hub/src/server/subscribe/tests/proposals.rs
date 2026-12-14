use protocol::client::listed::{Listed, ProposalListing, ProposalStanding};
use protocol::client::subscriptions::{Subject, Subscribe};
use protocol::client::{CLIENT_PROTOCOL_VERSION, HubFrame};
use protocol::worker::{Propose, Withdraw};

use super::given::{ok, start};
use crate::hub::tests::hub_in;
use crate::server::tests::Connection;

fn listings(frames: &[HubFrame]) -> Vec<&ProposalListing> {
    frames
        .iter()
        .filter_map(|frame| {
            if let HubFrame::Listed { listed: Listed::Proposal(listing), .. } = frame { Some(listing) } else { None }
        })
        .collect()
}

#[tokio::test]
async fn a_chip_gets_only_its_own_proposal_summary_and_changes_without_following_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut client = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;
    let ask = |key: &str| Propose {
        proposed: protocol::fixtures::proposal("p").current.proposed,
        key: key.into(),
        call: None,
        images: Vec::new(),
        attachments: Vec::new(),
    };
    let made = hub.propose(&"w".into(), "s".into(), ask("first")).await.unwrap().proposal;
    let starts =
        vec![start(1, Subject::Proposal { id: made.id.clone() }), start(2, Subject::Proposal { id: "missing".into() })];
    ok(&mut client, 1, Subscribe { stop: Vec::new(), start: starts }).await;
    client.until("the two summaries", |sent| listings(sent).len() >= 2).await;
    let first = listings(&client.sent);
    let missing = first.iter().find(|item| item.id.as_str() == "missing").unwrap();
    assert!(missing.summary.is_none());
    let found = first.iter().find(|item| item.id == made.id).unwrap();
    let summary = found.summary.as_ref().unwrap();
    assert_eq!(
        (&summary.session_id, &summary.title, summary.standing),
        (&made.session_id, &made.current.proposed.title, ProposalStanding::Waiting)
    );
    hub.propose(&"w".into(), "s".into(), ask("unrelated")).await.unwrap();
    let withdraw = Withdraw { id: made.id.clone(), why: "Decided already".into(), call: None };
    let withdrawn = hub.withdraw(&"s".into(), withdraw).await.unwrap().proposal;
    client
        .until("the chip to reflect the withdrawal", |sent| listings(sent).iter().any(|item| item.rev == withdrawn.rev))
        .await;
    let all = listings(&client.sent);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].id, made.id);
    assert_eq!(all[2].summary.as_ref().unwrap().standing, ProposalStanding::Withdrawn);
    assert!(
        !client.sent.iter().any(|frame| matches!(
            frame,
            HubFrame::Notice { .. } | HubFrame::Listed { listed: Listed::Session(_), .. }
        ))
    );
}

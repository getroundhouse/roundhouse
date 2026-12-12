use std::sync::Arc;

use github::{References, StandIn};
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Subject, Subscribe};
use protocol::client::{CLIENT_PROTOCOL_VERSION, HubFrame, HubNotice};
use protocol::model::{
    About, GithubRepositoryName, Issue, IssueNumber, IssueState, IssueSummary, Observation, Observed, Read, Reference,
    ReferenceAsk, ReferenceSaid,
};

use super::given::{ok, start};
use crate::hub::Hub;
use crate::hub::tests::hub_on_github_with;
use crate::server::tests::Connection;

fn twelve() -> ReferenceAsk {
    ReferenceAsk {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(12).unwrap(),
    }
}

/// With the GitHub it reads, which answers until it's dropped.
async fn hub_with_an_issue(dir: &std::path::Path) -> (Arc<Hub>, StandIn) {
    let about = About {
        url: "https://github.com/example/project/issues/12".into(),
        title: "Decide".into(),
        author: None,
        opened_at_ms: 1,
        comments: 0,
        labels: Vec::new(),
        body: String::new(),
    };
    let references = References::default();
    references.set(Reference::Issue(Issue {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(12).unwrap(),
        summary: Read { said: IssueSummary { about, state: IssueState::Open }, read_at_ms: 1 },
    }));
    let (hub, _, github) = hub_on_github_with(dir, &references).await;
    tokio::spawn(hub.clone().observe_github());
    (hub, github)
}

fn said_of_twelve(frame: &HubFrame) -> Option<&Observed<ReferenceSaid>> {
    let HubFrame::Notice { notice: HubNotice::Observation(Observation::Reference { reference, said, .. }), .. } = frame
    else {
        return None;
    };
    (*reference == twelve()).then_some(said)
}

fn current_of_twelve(frame: &HubFrame) -> Option<&ReferenceSaid> {
    let Observed::Current { value } = said_of_twelve(frame)? else { return None };
    Some(value)
}

/// Where the read the start asked for is kept before the hub has taken in that the start follows the chip, which a
/// busy machine can make happen, the start is sent that read as of when it was made, and then as current.
#[tokio::test]
async fn a_chip_is_listed_and_then_sent_what_github_says_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _github) = hub_with_an_issue(dir.path()).await;
    let mut client = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;

    let starts = vec![start(1, Subject::Reference { reference: twelve() })];
    ok(&mut client, 1, Subscribe { stop: Vec::new(), start: starts }).await;

    client.until("the current observation", |sent| sent.iter().any(|frame| current_of_twelve(frame).is_some())).await;
    let listed = client.sent.iter().find_map(|frame| {
        let HubFrame::Listed { listed: Listed::Reference(listed), .. } = frame else { return None };
        Some(listed)
    });
    let listed = listed.expect("listed first");
    assert_eq!((&listed.reference, listed.observations.as_slice()), (&twelve(), &[][..]), "not read yet");
    let said = client.sent.iter().find_map(current_of_twelve).unwrap();
    let ReferenceSaid::Issue(issue) = said else { panic!("{said:?}") };
    assert_eq!(issue.summary.about.title, "Decide");
}

use std::sync::Arc;

use github::{PullRequestState, PullRequests, StandIn};
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Subject, Subscribe, Subscription};
use protocol::client::{CLIENT_PROTOCOL_VERSION, HubFrame, HubNotice, ObservationNotice};
use protocol::model::{Observation, ObservationKey, Observed, OwnPullRequestSaid, PrState};

use super::given::{ok, start};
use crate::hub::tests::hub_on_github;
use crate::hub::{Hub, WorkspacePullRequestDetail};
use crate::server::tests::{Connection, WAIT};

async fn hub_with_a_pull_request(dir: &std::path::Path) -> (Arc<Hub>, PullRequests, StandIn) {
    let (hub, pull_requests, github) = hub_on_github(dir).await;
    pull_requests.set(7, PullRequestState::Open);
    tokio::spawn(hub.clone().observe_github());
    (hub, pull_requests, github)
}

async fn following(hub: &Arc<Hub>, starts: Vec<Subscription>) -> Connection {
    let mut connection = Connection::greeted(hub, CLIENT_PROTOCOL_VERSION).await;
    ok(&mut connection, 1, Subscribe { stop: Vec::new(), start: starts }).await;
    connection
}

fn observations(frame: &HubFrame) -> Vec<ObservationKey> {
    let listed = |observations: &[Observation]| observations.iter().map(Observation::key).collect();
    if let HubFrame::Listed { listed: kept, .. } = frame {
        return match kept {
            Listed::Hub(records) => listed(&records.observations),
            Listed::Workspace(workspace) => listed(&workspace.observations),
            Listed::Reference(reference) => listed(&reference.observations),
            Listed::Session(_) | Listed::Proposal(_) | Listed::Unknown => Vec::new(),
        };
    }
    let HubFrame::Notice { notice, .. } = frame else { return Vec::new() };
    ObservationNotice::try_from(notice.clone()).ok().map(|told| told.key()).into_iter().collect()
}

fn stands(frame: &HubFrame) -> Option<(PrState, u64)> {
    let HubFrame::Notice {
        notice: HubNotice::Observation(Observation::WorkspacePullRequest { workspace_id, pull_request, rev }),
        ..
    } = frame
    else {
        return None;
    };
    let (Observed::Current { value } | Observed::AsOf { value, .. }) = pull_request else { return None };
    let OwnPullRequestSaid { pull_request: Some(own) } = value else { return None };
    (workspace_id.as_str() == "w").then(|| (own.pull_request.summary.state, rev.get()))
}

fn listed_rev(frame: &HubFrame) -> Option<u64> {
    let HubFrame::Listed { listed: Listed::Hub(records), .. } = frame else { return None };
    Some(records.rev.get())
}

fn after_the_rest(hub: &Hub) {
    hub.notify(super::given::comment_made(hub, "why"));
}

fn has_the_rest(sent: &[HubFrame]) -> bool {
    sent.iter().any(|frame| matches!(frame, HubFrame::Notice { notice: HubNotice::Comment(_), .. }))
}

#[tokio::test]
async fn two_clients_that_follow_the_hub_are_both_sent_the_newer_summary_by_its_revision() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_with_a_pull_request(dir.path()).await;
    let mut one = following(&hub, vec![start(1, Subject::Hub)]).await;
    let mut two = following(&hub, vec![start(1, Subject::Hub)]).await;
    for client in [&mut one, &mut two] {
        client.until("its list", |sent| sent.iter().any(|frame| listed_rev(frame).is_some())).await;
    }

    hub.workspace_pull_request("w".into()).await.unwrap();
    // A separate task sends what a read found. Another read before it runs would leave only the newer summary to send.
    for client in [&mut one, &mut two] {
        client.until("the open pull request", |sent| sent.iter().any(|frame| stands(frame).is_some())).await;
    }
    pull_requests.set(7, PullRequestState::Merged);
    hub.workspace_pull_request("w".into()).await.unwrap();

    for client in [&mut one, &mut two] {
        let merged = |sent: &[HubFrame]| sent.iter().filter_map(stands).any(|(state, _)| state == PrState::Merged);
        client.until("the pull request merged", merged).await;
        let told: Vec<_> = client.sent.iter().filter_map(stands).collect();
        let [(PrState::Open, open), (PrState::Merged, merged)] = told.as_slice() else { panic!("{told:?}") };
        let list = client.sent.iter().find_map(listed_rev).unwrap();
        assert!(*merged > *open && *open > list, "{list}, {open}, {merged}");
    }
}

#[tokio::test]
async fn a_client_that_follows_the_hub_alone_is_sent_no_checks() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _pull_requests, _github) = hub_with_a_pull_request(dir.path()).await;
    hub.workspace_pull_request("w".into()).await.unwrap();
    // A separate task works out what to list from the read above.
    waiting::task::until(WAIT, "the hub to have the pull request's checks", || {
        hub.observation_value::<WorkspacePullRequestDetail>(&"w".into())
            .is_some_and(|detail| detail.pull_request.is_some())
    })
    .await;

    let mut hub_alone = following(&hub, vec![start(1, Subject::Hub)]).await;
    let both = following(&hub, vec![start(1, Subject::Hub), start(2, Subject::Workspace { id: "w".into() })]).await;

    let detail = |frame: &HubFrame| {
        let HubFrame::Listed { listed: Listed::Workspace(workspace), .. } = frame else { return None };
        workspace.observations.iter().find_map(|observation| {
            let Observation::WorkspacePullRequestDetail { detail, .. } = observation else { return None };
            Some(detail.clone())
        })
    };
    after_the_rest(&hub);
    hub_alone.until("the notice after the rest", has_the_rest).await;

    let checks = both.sent.iter().find_map(detail).expect("the workspace list has the pull request detail");
    let (Observed::Current { value } | Observed::AsOf { value, .. }) = checks else { panic!("{checks:?}") };
    assert!(value.pull_request.and_then(|detail| detail.checks).is_some_and(|checks| !checks.checks.is_empty()));
    let sent_alone: Vec<_> = hub_alone.sent.iter().flat_map(observations).collect();
    assert!(sent_alone.contains(&ObservationKey::WorkspacePullRequest { workspace_id: "w".into() }), "{sent_alone:?}");
    assert!(!sent_alone.iter().any(|key| matches!(key, ObservationKey::WorkspacePullRequestDetail { .. })));
}

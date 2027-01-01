//! The stand-in for GitHub has pull request 7 on `w`'s branch.

use std::sync::Arc;
use std::time::Duration;

use github::{PullRequestState, PullRequests, StandIn};
use protocol::client::{ErrorCode, HubNotice, ObservationNotice};
use protocol::model::{
    GithubRepositoryName, IssueNumber, Level, Observation, ObservationKey, Observed, OwnPullRequestDetail,
    OwnPullRequestSaid, PrState, PullRequest, PullRequestLink, PullRequestLinked, PullRequestNumber, Reference,
    ReferenceAsk, RepositoryUnseen,
};
use protocol::worker::ReadPullRequests;

use crate::hub::tests::hub_on_github;
use crate::hub::{Followed, Hub};

pub(super) async fn observing(dir: &std::path::Path) -> (Arc<Hub>, PullRequests, StandIn) {
    let (hub, pull_requests, github) = hub_on_github(dir).await;
    tokio::spawn(hub.clone().observe_github());
    (hub, pull_requests, github)
}

pub(super) async fn next<T>(feed: &mut crate::hub::Notices, of: impl Fn(ObservationNotice) -> Option<T>) -> T {
    let next = async {
        loop {
            if let Ok(notice) = ObservationNotice::try_from(std::sync::Arc::unwrap_or_clone(feed.recv().await.unwrap()))
                && let Some(picked) = of(notice)
            {
                return picked;
            }
        }
    };
    waiting::task::for_signal("the feed told of it", next).await
}

pub(super) fn summary(notice: ObservationNotice) -> Option<(Observed<OwnPullRequestSaid>, u64)> {
    let ObservationNotice::Copy(Observation::WorkspacePullRequest { workspace_id, pull_request, rev }) = notice else {
        return None;
    };
    (workspace_id.as_str() == "w").then(|| (pull_request, rev.get()))
}

/// It's current only once the task hears that a read ended, which can be after what the read kept is worked out.
pub(super) fn current_summary(notice: ObservationNotice) -> Option<(Observed<OwnPullRequestSaid>, u64)> {
    summary(notice).filter(|(said, _)| matches!(said, Observed::Current { .. }))
}

fn detail(notice: ObservationNotice) -> Option<Observed<OwnPullRequestDetail>> {
    let ObservationNotice::Copy(Observation::WorkspacePullRequestDetail { workspace_id, detail, .. }) = notice else {
        return None;
    };
    (workspace_id.as_str() == "w").then_some(detail)
}

fn unseen(notice: ObservationNotice) -> Option<Observed<Option<RepositoryUnseen>>> {
    let ObservationNotice::Copy(Observation::WorkspaceRepositoryUnseen { workspace_id, unseen, .. }) = notice else {
        return None;
    };
    (workspace_id.as_str() == "w").then_some(unseen)
}

fn removed(notice: ObservationNotice) -> Option<ObservationKey> {
    let ObservationNotice::Removed { observation, .. } = notice else { return None };
    Some(observation)
}

pub(super) fn state(said: &Observed<OwnPullRequestSaid>) -> Option<(PrState, bool)> {
    let (value, current) = match said {
        Observed::Current { value } => (value, true),
        Observed::AsOf { value, .. } => (value, false),
        Observed::NotKnown | Observed::Unknown => return None,
    };
    Some((value.pull_request.as_ref()?.pull_request.summary.state, current))
}

#[tokio::test]
async fn a_read_works_out_how_a_workspace_s_pull_request_stands_and_its_detail() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = observing(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();

    hub.workspace_pull_request("w".into()).await.unwrap();

    let (said, _) = next(&mut feed, summary).await;
    assert_eq!(state(&said), Some((PrState::Open, false)), "{said:?}");
    let Observed::AsOf { value: OwnPullRequestSaid { pull_request: Some(own) }, .. } = said else { panic!() };
    assert_eq!(own.pull_request.number.get(), 7);
    let detail = next(&mut feed, detail).await;
    let Observed::AsOf { value: OwnPullRequestDetail { pull_request: Some(detail) }, .. } = detail else {
        panic!("{detail:?}")
    };
    assert_eq!(detail.head, own.pull_request.summary.head);
    let checks = detail.checks.expect("its checks");
    assert_eq!(checks.checks.iter().map(|check| check.name.as_str()).collect::<Vec<_>>(), ["checks"]);
}

#[tokio::test]
async fn a_followed_workspace_s_pull_request_is_current_from_its_read_until_a_read_fails_or_nothing_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = observing(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();

    let following = hub.follow([Followed::Workspace("w".into())]);

    let (first, first_rev) = next(&mut feed, current_summary).await;
    assert_eq!(state(&first), Some((PrState::Open, true)), "{first:?}");
    next(&mut feed, |notice| detail(notice).filter(|detail| matches!(detail, Observed::Current { .. }))).await;

    hub.workspace_pull_request("w".into()).await.unwrap();
    pull_requests.set(7, PullRequestState::Merged);
    hub.workspace_pull_request("w".into()).await.unwrap();

    let (merged, merged_rev) = next(&mut feed, summary).await;
    assert_eq!(state(&merged), Some((PrState::Merged, true)), "the read that found the same told nothing");
    assert!(merged_rev > first_rev);

    pull_requests.fail(true);
    let _ = hub.workspace_pull_request("w".into()).await;

    assert_eq!(state(&next(&mut feed, summary).await.0), Some((PrState::Merged, false)), "as of the read before");

    pull_requests.fail(false);
    hub.workspace_pull_request("w".into()).await.unwrap();

    assert_eq!(state(&next(&mut feed, summary).await.0), Some((PrState::Merged, true)));

    drop(following);

    assert_eq!(state(&next(&mut feed, summary).await.0), Some((PrState::Merged, false)), "as of its last read");
}

#[tokio::test]
async fn a_repository_github_doesnt_show_is_worked_out_until_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = observing(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    pull_requests.hide(true);
    let mut feed = hub.subscribe_feed();

    let _ = hub.workspace_pull_request("w".into()).await;

    let hidden = next(&mut feed, unseen).await;
    assert!(matches!(hidden, Observed::AsOf { value: Some(_), .. }), "{hidden:?}");

    pull_requests.hide(false);
    hub.workspace_pull_request("w".into()).await.unwrap();

    assert!(matches!(next(&mut feed, unseen).await, Observed::AsOf { value: None, .. }));
}

#[tokio::test]
async fn switching_accounts_clears_a_previous_access_warning_without_waiting_for_another_read() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = observing(dir.path()).await;
    pull_requests.hide(true);
    let mut feed = hub.subscribe_feed();
    hub.workspace_pull_request("w".into()).await.unwrap_err();
    let Observed::AsOf { value: Some(warning), .. } = next(&mut feed, unseen).await else { panic!() };
    let (checked, _) = hub.reading_as(None).unwrap();
    assert_eq!(warning.account, Some(checked.0));

    crate::hub::pull_requests::tests::project_reads_as_grace(&hub).await;

    let gone = next(&mut feed, removed).await;
    assert_eq!(gone, ObservationKey::WorkspaceRepositoryUnseen { workspace_id: "w".into() });
    assert_eq!(hub.unseen_of(&"w".into()), None);
}

#[tokio::test]
async fn what_s_worked_out_of_a_pull_request_goes_with_its_link() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = observing(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();
    hub.workspace_pull_request("w".into()).await.unwrap();
    next(&mut feed, detail).await;
    let link = PullRequestLink {
        review: None,
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(9).unwrap(),
        url: "https://github.com/example/project/pull/9".into(),
    };
    let linked = PullRequestLinked { link: Some(link) };

    let relinked = hub.store.set_workspace_pull_request(&"w".into(), Some(&linked), None).unwrap().unwrap();
    hub.notify(HubNotice::Workspace(relinked));

    let gone = [next(&mut feed, removed).await, next(&mut feed, removed).await];
    assert_eq!(
        gone,
        [
            ObservationKey::WorkspacePullRequest { workspace_id: "w".into() },
            ObservationKey::WorkspacePullRequestDetail { workspace_id: "w".into() },
        ]
    );
}

/// A read of only the summary finds the new head, so the checks read before are of another commit.
#[tokio::test]
async fn a_push_leaves_the_detail_s_checks_not_known_until_they_re_read_for_its_head() {
    let dir = tempfile::tempdir().unwrap();
    let references = github::References::default();
    let (hub, pull_requests, _github) = crate::hub::tests::hub_on_github_with(dir.path(), &references).await;
    tokio::spawn(hub.clone().observe_github());
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();
    hub.workspace_pull_request("w".into()).await.unwrap();
    let Observed::AsOf { value: OwnPullRequestDetail { pull_request: Some(before) }, .. } =
        next(&mut feed, detail).await
    else {
        panic!("no detail")
    };
    assert!(before.checks.is_some());
    let mut pushed = protocol::fixtures::pull_request(7);
    pushed.summary.said.head = "head-8".into();
    references.set(Reference::PullRequest(PullRequest { history: None, stack: None, checks: None, ..pushed }));

    // Older than a chip's read is kept fresh for, so it's read again.
    hub.github_cache.age(Duration::from_mins(5));
    hub.references_read(
        &"w".into(),
        vec![ReferenceAsk { repository: own(), number: IssueNumber::try_from(7).unwrap() }],
    )
    .await
    .unwrap();

    let Observed::AsOf { value: OwnPullRequestDetail { pull_request: Some(after) }, .. } =
        next(&mut feed, detail).await
    else {
        panic!("no detail")
    };
    assert_eq!(after.head.as_str(), "head-8");
    assert_eq!(after.checks, None, "the checks of head-7 aren't head-8's");
    assert_eq!((after.history, after.stack), (before.history, before.stack));
}

#[tokio::test]
async fn a_hub_that_starts_again_has_each_as_of_its_read_and_its_first_pass_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = observing(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();
    hub.workspace_pull_request("w".into()).await.unwrap();
    next(&mut feed, detail).await;
    pull_requests.hide(true);
    let _ = hub.workspace_pull_request("w".into()).await;
    next(&mut feed, unseen).await;
    let before = hub.store.current_rev().unwrap();
    // The task that works out GitHub's observations holds the hub, so dropping it here doesn't wait for its writes.
    hub.observations_written().await;
    drop((hub, github));

    let again = crate::hub::tests::hub_in_again(dir.path());
    let mut feed = again.subscribe_feed();
    let (kept, _) = again.observations_at(&Level::Workspace { id: "w".into() }).await.unwrap();
    again.observe_github_once().await;

    let kinds: Vec<_> = kept.iter().map(Observation::key).collect();
    for kind in [
        ObservationKey::WorkspacePullRequest { workspace_id: "w".into() },
        ObservationKey::WorkspacePullRequestDetail { workspace_id: "w".into() },
        ObservationKey::WorkspaceRepositoryUnseen { workspace_id: "w".into() },
    ] {
        let observation = kept.iter().find(|observation| observation.key() == kind).expect("kept across the restart");
        assert!(observation.rev() > before, "{observation:?} after {before}");
        assert!(is_as_of(observation), "{observation:?}");
    }
    assert!(kinds.len() >= 3);
    let told: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone))
        .filter_map(|notice| ObservationNotice::try_from(notice).ok())
        .collect();
    assert_eq!(told, [], "the first pass found what was kept");
}

/// Recording none would have an app offer to create a pull request there.
#[tokio::test]
async fn a_hub_that_starts_again_keeps_a_repository_unseen_through_a_read_that_fails_otherwise() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, github) = observing(dir.path()).await;
    pull_requests.hide(true);
    let mut feed = hub.subscribe_feed();
    let _ = hub.workspace_pull_request("w".into()).await;
    let Observed::AsOf { value: Some(heard), as_of_ms } = next(&mut feed, unseen).await else { panic!("not unseen") };
    hub.observations_written().await;
    drop((hub, github));
    let again = crate::hub::tests::hub_in_again(dir.path());
    let account = again.store.hub_settings().unwrap().github.and_then(|github| github.account).unwrap();
    again.github_account_disconnect(account).await.unwrap();

    let failed = again.workspace_pull_request("w".into()).await;
    again.observe_reads_ended().await;

    assert_eq!(failed.unwrap_err().code, ErrorCode::Unavailable);
    let (kept, _) = again.observations_at(&Level::Workspace { id: "w".into() }).await.unwrap();
    let kept = kept.into_iter().find_map(|observation| {
        let Observation::WorkspaceRepositoryUnseen { unseen, .. } = observation else { return None };
        Some(unseen)
    });
    assert_eq!(kept, Some(Observed::AsOf { value: Some(heard), as_of_ms }), "as the read before the restart heard");
    assert_eq!(again.store.get_workspace(&"w".into()).unwrap().pull_request_link, None, "no none recorded");
}

fn is_as_of(observation: &Observation) -> bool {
    matches!(
        observation,
        Observation::WorkspacePullRequest { pull_request: Observed::AsOf { .. }, .. }
            | Observation::WorkspacePullRequestDetail { detail: Observed::AsOf { .. }, .. }
            | Observation::WorkspaceRepositoryUnseen { unseen: Observed::AsOf { .. }, .. }
    )
}

fn own() -> GithubRepositoryName {
    GithubRepositoryName::named("example/project")
}

#[tokio::test]
async fn a_pull_request_that_s_both_a_workspace_s_and_a_chip_s_is_read_once_and_both_say_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let references = github::References::default();
    let (hub, pull_requests, _github) = crate::hub::tests::hub_on_github_with(dir.path(), &references).await;
    tokio::spawn(hub.clone().observe_github());
    pull_requests.set(7, PullRequestState::Open);
    let mut feed = hub.subscribe_feed();
    let _workspace = hub.follow([Followed::Workspace("w".into())]);
    let (stands, _) = next(&mut feed, current_summary).await;
    let Observed::Current { value: OwnPullRequestSaid { pull_request: Some(workspace_s) } } = stands else {
        panic!("{stands:?}")
    };
    let chip = ReferenceAsk { repository: own(), number: IssueNumber::try_from(7).unwrap() };

    let _chip = hub.follow([Followed::Reference(chip.clone())]);

    let said = next(&mut feed, |notice| {
        let ObservationNotice::Copy(Observation::Reference { reference, said, .. }) = notice else { return None };
        (reference == chip).then_some(said)
    })
    .await;
    let Observed::AsOf { value: protocol::model::ReferenceSaid::PullRequest(chip_said), .. } = said else {
        panic!("{said:?}")
    };
    assert_eq!(chip_said, workspace_s.pull_request, "the chip says what the workspace's says");
    assert_eq!(references.queries(), 0, "read once, for the workspace, and not again for the chip");
}

#[tokio::test]
async fn reading_a_lower_pull_request_updates_the_workspace_above_it() {
    let dir = tempfile::tempdir().unwrap();
    let references = github::References::default();
    let (hub, pulls, _github) = crate::hub::tests::hub_on_github_with(dir.path(), &references).await;
    tokio::spawn(hub.clone().observe_github());
    pulls.set(3, PullRequestState::Closed);
    pulls.set(7, PullRequestState::Open);
    pulls.stack(&[3, 7]);
    let mut feed = hub.subscribe_feed();
    let stack = |notice| {
        let Observed::AsOf { value, .. } = detail(notice)? else { return None };
        Some(value.pull_request?.stack.expect("the stack stays visible throughout"))
    };
    let three = PullRequestNumber::try_from(3).unwrap();
    hub.workspace_pull_request("w".into()).await.unwrap();
    let before = next(&mut feed, stack).await;
    assert!(before.dependencies.is_empty());
    assert_eq!(before.linear, Some(true));

    let ask = ReadPullRequests { pull_requests: three.into() };
    pulls.set(3, PullRequestState::Open);
    hub.remote_for_agent(&"w".into(), ask.clone()).await.unwrap();

    let reopened = next(&mut feed, stack).await;
    assert_eq!(reopened.dependencies, [three]);
    assert_eq!(reopened.linear, None, "the workspace's head hasn't been compared with the reopened dependency");

    pulls.set(3, PullRequestState::Merged);
    hub.remote_for_agent(&"w".into(), ask).await.unwrap();

    let after = next(&mut feed, stack).await;
    assert!(after.dependencies.is_empty());
    assert_eq!(after.members.unwrap()[0].state, Some(PrState::Merged));

    // A chip can learn about either PR without reading the stack.
    for n in [3, 7] {
        let mut pr = protocol::fixtures::pull_request(n);
        if n == 7 {
            pr.summary.said.state = PrState::Merged;
        }
        references.set(Reference::PullRequest(pr));
        hub.github_cache.age(Duration::from_mins(5));
        let ask = ReferenceAsk { repository: own(), number: IssueNumber::try_from(n).unwrap() };
        hub.references_read(&"w".into(), vec![ask]).await.unwrap();
        let changed = next(&mut feed, stack).await;
        assert_eq!(changed.dependencies, [three]);
        let members = changed.members.unwrap();
        assert_eq!(members[0].state, Some(PrState::Open));
        assert_eq!(members[1].state, Some(if n == 7 { PrState::Merged } else { PrState::Open }));
    }
}

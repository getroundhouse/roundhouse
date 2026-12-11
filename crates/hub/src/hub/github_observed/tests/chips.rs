use std::sync::Arc;
use std::time::Duration;

use github::{References, StandIn};
use protocol::client::ObservationNotice;
use protocol::model::{
    About, GithubRepositoryName, Issue, IssueNumber, IssueSaid, IssueState, IssueSummary, Observation, ObservationKey,
    Observed, Read, Reference, ReferenceAsk, ReferenceSaid,
};

use crate::hub::tests::hub_on_github_with;
use crate::hub::{Followed, Hub};

const WAIT: Duration = Duration::from_secs(10);

/// Older than any read of a chip is kept fresh for, so the next ask reads it again.
const STALE: Duration = Duration::from_mins(5);

/// Longer than the cache keeps what nothing asks for.
const FORGOTTEN: Duration = Duration::from_hours(24 * 8);

fn number(n: u64) -> IssueNumber {
    IssueNumber::try_from(n).unwrap()
}

/// An ask for the reference `n` in `example/project`, the repository the hub's test workspace is on.
fn own(n: u64) -> ReferenceAsk {
    ReferenceAsk { repository: GithubRepositoryName::named("example/project"), number: number(n) }
}

fn summary(title: &str, n: u64) -> IssueSummary {
    let about = About {
        url: format!("https://github.com/example/project/issues/{n}"),
        title: title.to_string(),
        author: Some("ada".into()),
        opened_at_ms: 1,
        comments: 0,
        labels: Vec::new(),
        body: String::new(),
    };
    IssueSummary { about, state: IssueState::Open }
}

fn issue(n: u64, title: &str) -> Reference {
    Reference::Issue(Issue {
        repository: GithubRepositoryName::named("example/project"),
        number: number(n),
        summary: Read { said: summary(title, n), read_at_ms: 1 },
    })
}

fn said(n: u64, title: &str) -> ReferenceSaid {
    ReferenceSaid::Issue(IssueSaid {
        repository: GithubRepositoryName::named("example/project"),
        number: number(n),
        summary: summary(title, n),
    })
}

/// With the GitHub it reads, which answers until it's dropped.
async fn observing(dir: &std::path::Path, references: &References) -> (Arc<Hub>, StandIn) {
    let (hub, _, github) = hub_on_github_with(dir, references).await;
    tokio::spawn(hub.clone().observe_github());
    (hub, github)
}

async fn read_again(hub: &Hub, asks: &[ReferenceAsk]) {
    hub.github_cache.age(STALE);
    hub.references_read(&"w".into(), asks.to_vec()).await.unwrap();
}

async fn next(feed: &mut crate::hub::Notices) -> ObservationNotice {
    let next = async {
        loop {
            if let Ok(notice) = ObservationNotice::try_from(std::sync::Arc::unwrap_or_clone(feed.recv().await.unwrap()))
            {
                return notice;
            }
        }
    };
    tokio::time::timeout(WAIT, next).await.expect("the feed told of an observation")
}

async fn next_of(feed: &mut crate::hub::Notices, ask: &ReferenceAsk) -> (Observed<ReferenceSaid>, u64) {
    let ObservationNotice::Copy(Observation::Reference { reference, said, rev }) = next(feed).await else {
        panic!("not a copy of a chip's")
    };
    assert_eq!(reference, *ask);
    (said, rev.get())
}

fn current(value: ReferenceSaid) -> Observed<ReferenceSaid> {
    Observed::Current { value }
}

#[tokio::test]
async fn a_followed_chip_is_current_from_its_read_and_moves_only_as_github_says_something_else() {
    let dir = tempfile::tempdir().unwrap();
    let references = References::default();
    references.set(issue(12, "Decide"));
    let (hub, _github) = observing(dir.path(), &references).await;
    let mut feed = hub.subscribe_feed();

    let following = hub.follow([Followed::Reference(own(12))]);

    let (first, first_rev) = next_of(&mut feed, &own(12)).await;
    assert_eq!(first, current(said(12, "Decide")));

    read_again(&hub, &[own(12)]).await;
    references.set(issue(12, "Decided"));
    read_again(&hub, &[own(12)]).await;

    let (changed, changed_rev) = next_of(&mut feed, &own(12)).await;
    assert_eq!(changed, current(said(12, "Decided")), "the read that found the same told nothing");
    assert!(changed_rev > first_rev);

    references.fail(true);
    read_again(&hub, &[own(12)]).await;

    let (failed, _) = next_of(&mut feed, &own(12)).await;
    let Observed::AsOf { value, .. } = failed else { panic!("{failed:?}") };
    assert_eq!(value, said(12, "Decided"));

    references.fail(false);
    read_again(&hub, &[own(12)]).await;

    assert_eq!(next_of(&mut feed, &own(12)).await.0, current(said(12, "Decided")));

    drop(following);

    let (let_go, _) = next_of(&mut feed, &own(12)).await;
    assert!(matches!(let_go, Observed::AsOf { ref value, .. } if *value == said(12, "Decided")), "{let_go:?}");
}

#[tokio::test]
async fn a_chip_read_before_it_was_followed_is_as_of_that_read_and_a_missing_one_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let references = References::default();
    references.set(issue(12, "Decide"));
    let (hub, _github) = observing(dir.path(), &references).await;
    hub.references_read(&"w".into(), vec![own(12), own(13)]).await.unwrap();
    let mut feed = hub.subscribe_feed();

    let _twelve = hub.follow([Followed::Reference(own(12))]);

    let (before, _) = next_of(&mut feed, &own(12)).await;

    assert!(matches!(before, Observed::AsOf { ref value, .. } if *value == said(12, "Decide")), "{before:?}");
    read_again(&hub, &[own(12)]).await;
    let (now, _) = next_of(&mut feed, &own(12)).await;
    assert_eq!(now, current(said(12, "Decide")));

    let _thirteen = hub.follow([Followed::Reference(own(13))]);

    let (missing, _) = next_of(&mut feed, &own(13)).await;
    assert!(
        matches!(
            missing,
            Observed::AsOf { value: ReferenceSaid::Missing, .. } | Observed::Current { value: ReferenceSaid::Missing }
        ),
        "{missing:?}"
    );
}

#[tokio::test]
async fn a_chip_the_cache_forgets_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let references = References::default();
    references.set(issue(12, "Decide"));
    references.set(issue(14, "Another"));
    let (hub, _github) = observing(dir.path(), &references).await;
    let mut feed = hub.subscribe_feed();
    let following = hub.follow([Followed::Reference(own(12))]);
    next_of(&mut feed, &own(12)).await;
    drop(following);
    next_of(&mut feed, &own(12)).await;

    hub.github_cache.age(FORGOTTEN);
    hub.references_read(&"w".into(), vec![own(14)]).await.unwrap();

    let ObservationNotice::Removed { observation, .. } = next(&mut feed).await else { panic!("not a removal") };
    assert_eq!(observation, ObservationKey::Reference { reference: own(12) });
}

#[tokio::test]
async fn a_hub_that_starts_again_removes_what_its_cache_no_longer_has() {
    use crate::hub::observations::Referenced;
    use crate::hub::tests::{hub_in, hub_in_again};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.observation_worked_out::<Referenced>(own(12), ReferenceSaid::Missing, 1_000).await.result().unwrap();
    drop(hub);
    let again = hub_in_again(dir.path());
    let mut feed = again.subscribe_feed();

    tokio::spawn(again.clone().observe_github());

    let ObservationNotice::Removed { observation, .. } = next(&mut feed).await else { panic!("not a removal") };
    assert_eq!(observation, ObservationKey::Reference { reference: own(12) });
}

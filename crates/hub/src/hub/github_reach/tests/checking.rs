use std::sync::Arc;
use std::sync::atomic::Ordering;

use github::{Answer, Gate, Script, StandIn};
use protocol::client::HubNotice;
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::github_apps::GithubManifestCode;
use protocol::model::{GithubToken, InstalledApp, Observation, Observed, Reach, RepoUrl, Unlinked};
use tokio::sync::watch;

use super::super::CHECKED_AGAIN_EVERY;
use super::support::{CLI, account, checking, checking_counted, reads, told, told_within};
use crate::github_logins::DefaultCredential;
use crate::hub::tests::hub_calling_github;
use crate::hub::{Hub, RepositoryReach, RepositoryUnlinked};

fn refused_as(username: &str) -> Reach {
    let reason = "Permission to cli/cli.git denied.".into();
    Reach::Refused { repository: CLI, username: username.into(), reason, installation: None }
}

async fn refusing() -> StandIn {
    let refused = Answer::git_says(403, "Permission to cli/cli.git denied.");
    StandIn::with(Script { pushes: vec![("cli/cli", vec![refused])], ..Script::default() }).await
}

/// Tests of a login finish linking before starting the watcher. Its first scan can see an address without a link.
async fn says_cli(hub: &Arc<Hub>) {
    reads(hub, "https://github.com/cli/cli.git").await;
}

async fn listed(hub: &Hub) -> Option<Observed<Reach>> {
    let records = hub.records_list().await.unwrap();
    records.observations.into_iter().find_map(|observation| {
        let Observation::RepositoryReach { repo, reach, .. } = observation else { return None };
        (repo.as_str() == "repo-r").then_some(reach)
    })
}

fn left_by_the_last_run(hub: &Hub, reach: &Reach, answered_at_ms: i64) {
    hub.observations.keep_as_read::<RepositoryReach>("repo-r".into(), reach.clone(), answered_at_ms);
}

fn told_any_reach(feed: &mut crate::hub::Notices) -> bool {
    std::iter::from_fn(|| feed.try_recv().ok())
        .any(|notice| matches!(&*notice, HubNotice::Observation(Observation::RepositoryReach { .. })))
}

/// The address is still to be read, so the last run's record names which repository on GitHub to check.
#[tokio::test]
async fn as_the_hub_starts_each_repository_the_last_run_recorded_is_checked_again_with_the_default() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    left_by_the_last_run(&hub, &Reach::Pushes { repository: CLI, username: "grace".into() }, 5);
    let mut feed = hub.subscribe_feed();
    let (_credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let started_ms = crate::store::now_ms();

    let _checking = checking(&hub, following);
    let reach = told(&mut feed).await;

    assert_eq!((reach.repo.as_str(), &reach.observed), ("repo-r", &Observed::Current { value: refused_as("ada") }));
    let answered_at_ms = hub.observations.read_at::<RepositoryReach>(&"repo-r".into());
    assert!(answered_at_ms.is_some_and(|at| at >= started_ms), "{answered_at_ms:?}");
    assert_eq!(listed(&hub).await, Some(reach.observed));
    assert!(github.asked()[0].starts_with("get /cli/cli.git/info/refs?service=git-receive-pack "));
}

/// An answer for another login is replaced by not knowing.
#[tokio::test]
async fn a_check_github_doesnt_answer_keeps_what_it_last_answered_for_the_login() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), crate::hub::tests::NO_GITHUB.to_string());
    left_by_the_last_run(&hub, &refused_as("ada"), 5);
    let mut feed = hub.subscribe_feed();
    let (credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let (_checking, completed) = checking_counted(&hub, following);

    waiting::task::wait("the check never finished", || completed.load(Ordering::SeqCst) >= 1).await;
    let told_nothing = !told_any_reach(&mut feed);
    let kept = listed(&hub).await;
    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("grace", "g-token")));
    let unknown = told(&mut feed).await;

    assert!(told_nothing);
    assert_eq!(kept, Some(Observed::AsOf { value: refused_as("ada"), as_of_ms: 5 }));
    assert!(matches!(unknown.observed, Observed::Current { value: Reach::CouldntTell { .. } }), "{unknown:?}");
}

#[tokio::test]
async fn a_repository_is_checked_once_a_worker_reads_its_address_and_every_client_told() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    let mut feed = hub.subscribe_feed();
    let (credential, following) = watch::channel(crate::github_logins::ProjectCredentials::new(no_account()));
    let _checking = checking(&hub, following);

    says_cli(&hub).await;
    let none = told(&mut feed).await;
    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let refused = told(&mut feed).await;

    assert_eq!(none.reach(), Reach::Blocked { repository: CLI, reason: "Connect one".into() });
    assert_eq!(refused.reach(), refused_as("ada"));
    assert_eq!(github.asked().len(), 1, "GitHub was asked only with the account");
}

/// A repository added again has its address read again, and the new one checked.
#[tokio::test]
async fn a_repository_is_checked_for_what_its_address_names_as_each_is_read() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    left_by_the_last_run(&hub, &refused_as("ada"), 5);
    reads(&hub, "https://example.com/ada/roundhouse.git").await;
    let mut feed = hub.subscribe_feed();
    let (_credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let _checking = checking(&hub, following);

    let elsewhere = told(&mut feed).await;
    hub.store.add_project(&"again".into(), &"repo-again".into(), "repo", "/repo", 0).unwrap();
    reads(&hub, "git@github.com:cli/cli.git").await;
    let on_github = told(&mut feed).await;

    assert_eq!(elsewhere.reach(), Reach::NotOnGithub);
    assert_eq!(on_github.reach(), refused_as("ada"));
    assert_eq!(github.asked().len(), 1, "only cli/cli was asked of GitHub");
}

#[tokio::test]
async fn a_new_default_or_a_renewed_login_has_every_repository_checked_again_with_it() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    says_cli(&hub).await;
    let mut feed = hub.subscribe_feed();
    let (credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let _checking = checking(&hub, following);
    let ada = told(&mut feed).await;

    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("grace", "g-token")));
    let grace = told(&mut feed).await;
    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("grace", "g-renewed")));
    github.until_asked(3).await;

    assert_eq!((ada.reach(), grace.reach()), (refused_as("ada"), refused_as("grace")));
    // `grace:g-renewed`.
    assert!(github.asked()[2].contains("authorization: basic z3jhy2u6zy1yzw5ld2vk\r\n"), "{}", github.asked()[2]);
}

/// GitHub answers the first login's check only once the default has changed twice.
#[tokio::test]
async fn an_answer_for_a_login_that_has_since_changed_is_let_go_of() {
    let gate = Gate::closed();
    let held = Answer::After(gate.clone(), Box::new(Answer::takes_pushes()));
    let github = StandIn::with(Script { pushes: vec![("cli/cli", vec![held])], ..Script::default() }).await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    says_cli(&hub).await;
    let mut feed = hub.subscribe_feed();
    let (credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let _checking = checking(&hub, following);
    github.until_asked(1).await;

    credential.send_replace(crate::github_logins::ProjectCredentials::new(no_account()));
    let none = told(&mut feed).await;
    gate.open();
    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("grace", "g-token")));
    let grace = told(&mut feed).await;

    assert_eq!(none.reach(), Reach::Blocked { repository: CLI, reason: "Connect one".into() });
    assert_eq!(grace.reach(), Reach::Pushes { repository: CLI, username: "grace".into() });
    assert_eq!(listed(&hub).await, Some(grace.observed));
}

/// What's recorded is changed behind the hub's back, so checking again changes it back, which the feed tells of. Time
/// moves only by tokio's paused clock.
#[tokio::test]
async fn every_half_hour_each_repository_is_checked_again() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), crate::hub::tests::NO_GITHUB.to_string());
    let mut feed = hub.subscribe_feed();
    let (_credential, following) = watch::channel(crate::github_logins::ProjectCredentials::new(no_account()));
    says_cli(&hub).await;
    let _checking = checking(&hub, following);
    told(&mut feed).await;
    hub.observations.keep_as_read::<RepositoryReach>("repo-r".into(), Reach::NotOnGithub, 0);

    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let again = told_within(&mut feed, CHECKED_AGAIN_EVERY * 2).await;

    assert_eq!(again.reach(), Reach::Blocked { repository: CLI, reason: "Connect one".into() });
    assert!(started.elapsed() >= CHECKED_AGAIN_EVERY / 2, "checked again after {:?}", started.elapsed());
}

/// Named by its username, not the name it commits as.
#[tokio::test]
async fn the_hub_checks_with_the_default_its_logins_work_out() {
    let github = StandIn::with(Script {
        users: vec![("a-token", Answer::user_with_profile(7, "ada", Some("Ada Lovelace"), None))],
        pushes: vec![("cli/cli", vec![Answer::takes_pushes()])],
        ..Script::default()
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    says_cli(&hub).await;
    let mut feed = hub.subscribe_feed();
    let _checking = tokio::spawn(Arc::clone(&hub).watch_github_reach());

    assert!(matches!(told(&mut feed).await.reach(), Reach::Blocked { repository, .. } if repository == CLI));

    let connect = GithubAccountConnect { token: GithubToken::new("a-token"), id: None };
    hub.github_account_connect(connect).await.unwrap();
    let reach = told(&mut feed).await;

    assert_eq!(reach.reach(), Reach::Pushes { repository: CLI, username: "ada".into() });
}

#[tokio::test]
async fn a_push_check_uses_the_project_account_even_with_a_different_hub_default() {
    let github =
        StandIn::with(Script { pushes: vec![("cli/cli", vec![Answer::takes_pushes()])], ..Script::default() }).await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    says_cli(&hub).await;
    crate::hub::tests::reading_as_ada(&hub);
    let grace = crate::hub::tests::connect_github(&hub, 8, "grace", "g-token");
    let project = hub.store.get_project(&"r".into()).unwrap();
    hub.project_github_set(protocol::client::github_accounts::ProjectGithubSet {
        project: project.id,
        expected: project.rev,
        account: Some(grace),
        apply_to: vec![],
    })
    .await
    .unwrap();
    let mut feed = hub.subscribe_feed();
    let _checking = tokio::spawn(Arc::clone(&hub).watch_github_reach());
    assert_eq!(told(&mut feed).await.reach(), Reach::Pushes { repository: CLI, username: "grace".into() });
}

/// A GitHub App's installation on adalabs, which making the app makes the default, is refused `cli/cli`, which
/// isn't adalabs's, and the record names its bot, and where its app is installed, not the `x-access-token` git gives.
#[tokio::test]
async fn an_installation_the_default_refused_a_repository_is_named_as_its_bot() {
    let ends = jiff::Timestamp::from_millisecond(crate::store::now_ms() + 60 * 60 * 1000).unwrap();
    let denied = "Permission to cli/cli.git denied to ada-roundhouse[bot].";
    let github = StandIn::with(Script {
        conversions: vec![("a-code", Answer::app_made(9, "ada-roundhouse", (2, "adalabs")))],
        named: vec![("ada-roundhouse[bot]", Answer::user(41, "ada-roundhouse[bot]", None))],
        installations: vec![Answer::installations(&[(70, 2, "adalabs")])],
        minted: vec![(70, vec![Answer::installation_token("ghs_first", &ends.to_string())])],
        pushes: vec![("cli/cli", vec![Answer::git_says(403, denied)])],
        ..Script::default()
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    hub.github_app_make(GithubManifestCode::new("a-code")).await.unwrap();
    says_cli(&hub).await;
    let mut feed = hub.subscribe_feed();

    let _checking = tokio::spawn(Arc::clone(&hub).watch_github_reach());
    let reach = told(&mut feed).await;

    let installation = Some(InstalledApp { slug: "ada-roundhouse".into(), on: "adalabs".into() });
    let username = "ada-roundhouse[bot]".into();
    assert_eq!(reach.reach(), Reach::Refused { repository: CLI, username, reason: denied.into(), installation });
}

/// Asks GitHub nothing of it: with no account a push is blocked, until the links have asked as a connected account it
/// can't be told, and where no account can see it, nor can the default.
#[tokio::test]
async fn a_repository_that_isnt_linked_says_what_a_push_meets_by_why_without_asking_github() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    let cli = RepoUrl::try_from("https://github.com/cli/cli.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&cli)).unwrap();
    hub.observations.keep_as_read::<RepositoryUnlinked>("repo-r".into(), Unlinked::NoAccount, 5);
    let mut feed = hub.subscribe_feed();
    let (credential, following) = watch::channel(crate::github_logins::ProjectCredentials::new(no_account()));
    let _checking = checking(&hub, following);

    let blocked = told(&mut feed).await;
    credential.send_replace(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let not_asked_as_ada = told(&mut feed).await;
    let not_found = Unlinked::NotFound { said: "Could not resolve to a Repository.".into() };
    hub.observations.keep_as_read::<RepositoryUnlinked>("repo-r".into(), not_found, 6);
    // As the hub's links tell it, once they've looked for the link again as the new account.
    hub.links.read.notify_one();
    let not_found = told(&mut feed).await;

    assert_eq!(blocked.reach(), Reach::Blocked { repository: CLI, reason: "Connect one".into() });
    assert!(matches!(not_asked_as_ada.reach(), Reach::CouldntTell { .. }), "{not_asked_as_ada:?}");
    assert_eq!(not_found.reach(), Reach::NotFound { repository: CLI, username: "ada".into(), installation: None });
    assert!(github.asked().is_empty(), "{:?}", github.asked());
}

fn no_account() -> DefaultCredential {
    DefaultCredential::NoAccount { reason: "Connect one".into() }
}

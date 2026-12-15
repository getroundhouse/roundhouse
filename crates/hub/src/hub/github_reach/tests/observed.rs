use github::{Answer, Repositories, Script, StandIn};
use protocol::model::{Observation, Observed, Reach, RepoUrl};
use protocol::worker::{RepoUrlReply, WorkerRequest, WorkerResponse};
use rusqlite::Connection;
use tokio::sync::watch;

use super::support::{CLI, account, checking, told};
use crate::hub::tests::{hub_calling_github, hub_calling_github_again, reading_as_ada, serving};
use crate::hub::{Hub, RepositoryReach, linked_on_github};
use crate::store::BEFORE_REACH_OBSERVED;
use crate::store::columns::OneValue;
use crate::store::older::store_from_before;
use crate::worker_link::WorkerLink;

/// Refuses every push to `cli/cli`, which it has as `R_cli`.
async fn refusing() -> StandIn {
    let refused = Answer::git_says(403, "Permission to cli/cli.git denied.");
    let repositories = Repositories::default();
    repositories.set("R_cli", "cli/cli");
    let script =
        Script { pushes: vec![("cli/cli", vec![refused])], repositories: Some(repositories), ..Script::default() };
    StandIn::with(script).await
}

fn refused() -> Reach {
    let reason = "Permission to cli/cli.git denied.".into();
    Reach::Refused { repository: CLI, username: "ada".into(), reason, installation: None }
}

async fn listed(hub: &Hub, repo: &str) -> Option<Observed<Reach>> {
    let records = hub.records_list().await.unwrap();
    records.observations.into_iter().find_map(|observation| {
        let Observation::RepositoryReach { repo: of, reach, .. } = observation else { return None };
        (of.as_str() == repo).then_some(reach)
    })
}

fn cli() -> RepoUrl {
    RepoUrl::try_from("https://github.com/cli/cli.git".to_string()).unwrap()
}

fn on_cli(hub: &Hub) {
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&cli())).unwrap();
    linked_on_github(hub, &cli());
}

#[tokio::test]
async fn a_reach_is_kept_across_a_restart_as_of_githubs_answer() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    on_cli(&hub);
    let mut feed = hub.subscribe_feed();
    let (_credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let checks = checking(&hub, following);
    let answered = told(&mut feed).await;
    let answered_at_ms = hub.observations.read_at::<RepositoryReach>(&"repo-r".into());
    checks.abort();
    hub.observations_written().await;
    drop(hub);

    let again = hub_calling_github_again(dir.path(), github.api());

    let observed = listed(&again, "repo-r").await;
    let Some(Observed::AsOf { value, as_of_ms }) = observed else { panic!("{observed:?}") };
    assert_eq!((value, Some(as_of_ms)), (refused(), answered_at_ms));
    assert_eq!(answered.observed, Observed::Current { value: refused() }, "it was current in this run when answered");
}

#[tokio::test]
async fn a_repository_from_before_opens_with_its_reach_not_known_until_the_first_check() {
    let dir = tempfile::tempdir().unwrap();
    let rows = r#"UPDATE repos SET url = 'https://github.com/cli/cli.git', url_to_read = 0 WHERE id = 'r';
        INSERT INTO github_reach (repo_id, reach, answered_at_ms)
            VALUES ('r', '{"state":"not_found","repository":"cli/cli","username":"ada"}', 5);"#;
    drop(store_from_before(dir.path(), BEFORE_REACH_OBSERVED, rows));
    let github = refusing().await;

    let hub = hub_calling_github_again(dir.path(), github.api());
    let repository = hub.store.repository_in(&"r".into(), None).unwrap();
    let before_a_check = listed(&hub, repository.id.as_str()).await;
    linked_on_github(&hub, &cli());
    let mut feed = hub.subscribe_feed();
    let (_credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let _checking = checking(&hub, following);
    let checked = told(&mut feed).await;

    let db = Connection::open(dir.path().join("hub.db")).unwrap();
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_schema WHERE name = 'github_reach'")
        .unwrap()
        .query_map([], OneValue::read)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(tables, [] as [String; 0]);
    assert_eq!(
        hub.store.get_project(&"r".into()).unwrap().origin.url().map(ToString::to_string).as_deref(),
        Some("https://github.com/cli/cli.git")
    );
    assert_eq!(before_a_check, None, "not known");
    assert_eq!(checked.reach(), refused());
}

/// The checks have a worker on the hub's machine read the address as they start, rather than once a worker next links.
#[tokio::test]
async fn as_the_checks_start_a_repository_whose_reach_and_address_arent_known_has_its_address_read_and_is_checked() {
    let github = refusing().await;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), github.api());
    let address = RepoUrl::try_from("https://github.com/cli/cli.git".to_string()).unwrap();
    let here = WorkerLink::answering(move |request| {
        assert!(matches!(request, WorkerRequest::ReadRepoUrl(_)), "{request:?}");
        Some(Ok(WorkerResponse::RepoUrl(RepoUrlReply { url: Some(address.clone()) })))
    });
    serving(&hub, &here);
    reading_as_ada(&hub);
    let mut feed = hub.subscribe_feed();
    let (_credential, following) =
        watch::channel(crate::github_logins::ProjectCredentials::new(account("ada", "a-token")));
    let _linking = tokio::spawn(std::sync::Arc::clone(&hub).watch_repo_links(false));

    let _checking = checking(&hub, following);
    let checked = told(&mut feed).await;

    assert_eq!(checked.reach(), refused());
}

#[tokio::test]
async fn a_reach_is_forgotten_with_its_repository() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_calling_github(dir.path(), crate::hub::tests::NO_GITHUB.to_string());
    let pushes = Reach::Pushes { repository: CLI, username: "ada".into() };
    hub.store.add_project(&"gone".into(), &"repo-gone".into(), "gone", "/gone", 1_000).unwrap();
    hub.observation_read::<RepositoryReach>("repo-gone".into(), pushes.clone(), 1_000).await.result().unwrap();
    hub.observation_read::<RepositoryReach>("repo-r".into(), pushes, 1_000).await.result().unwrap();
    let kept = hub.observations.keeps::<RepositoryReach>(&"repo-gone".into());
    hub.observations_written().await;
    drop(hub);
    let db = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    db.execute("DELETE FROM repositories WHERE id = 'repo-gone'", []).unwrap();

    let again = hub_calling_github_again(dir.path(), crate::hub::tests::NO_GITHUB.to_string());

    assert!(kept, "while the repository was there");
    assert!(listed(&again, "repo-r").await.is_some());
    assert!(!again.observations.keeps::<RepositoryReach>(&"repo-gone".into()));
}

#[tokio::test]
async fn a_reach_of_the_machines_own_login_from_a_cache_file_reads_as_unknown() {
    for said in [
        r#"{"state":"machine_own","repository":"cli/cli"}"#,
        r#"{"state":"pushes_as_machine_own","repository":"cli/cli"}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_calling_github(dir.path(), crate::hub::tests::NO_GITHUB.to_string());
        let pushes = Reach::Pushes { repository: CLI, username: "ada".into() };
        hub.observation_read::<RepositoryReach>("repo-r".into(), pushes, 1_000).await.result().unwrap();
        hub.observations_written().await;
        drop(hub);
        let file = Connection::open(dir.path().join("github-cache.db")).unwrap();
        file.execute("UPDATE observed_repository_reach SET said = ?", [said]).unwrap();

        let again = hub_calling_github_again(dir.path(), crate::hub::tests::NO_GITHUB.to_string());

        let unknown = Observed::AsOf { value: Reach::Unknown, as_of_ms: 1_000 };
        assert_eq!(listed(&again, "repo-r").await, Some(unknown), "{said}");
    }
}

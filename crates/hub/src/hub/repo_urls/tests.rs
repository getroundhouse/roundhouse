use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Project, RepoOrigin, RepoUrl, Workspace};
use protocol::provider::WorkerEnvironment;
use protocol::worker::{ReadRepoUrl, RepoSource, RepoUrlReply};
use test_worker::WorkerAnswer;

use super::READ_WITHIN;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_stand_in_workers};
use crate::store::WorkspacePlacement;

fn roundhouse() -> RepoUrl {
    RepoUrl::try_from("https://github.com/ada/roundhouse.git".to_owned()).unwrap()
}

fn fetches_from_roundhouse(asked: &Asked) {
    asked.on(|_: &ReadRepoUrl| Some(Ok(RepoUrlReply { url: Some(roundhouse()) })));
}

fn paths_read(asked: &Asked) -> Vec<String> {
    asked.requests::<ReadRepoUrl>().into_iter().map(|read| read.path).collect()
}

async fn told(feed: &mut crate::hub::Notices) -> Project {
    let repo = async {
        loop {
            if let HubNotice::Project(repo) = std::sync::Arc::unwrap_or_clone(feed.recv().await.unwrap()) {
                return repo;
            }
        }
    };
    waiting::task::for_signal("the feed told of no repository", repo).await
}

fn to_read(hub: &Hub) -> Vec<String> {
    hub.store.repos_to_read().unwrap().into_iter().map(|repo| repo.id.to_string()).collect()
}

#[tokio::test]
async fn an_address_is_read_once_by_the_first_worker_to_connect_on_this_machine_and_announced() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    fetches_from_roundhouse(&asked);
    let mut feed = hub.subscribe_feed();
    let before = hub.store.get_project(&"r".into()).unwrap();

    let link = hub.ensure_worker(&"w".into()).await.unwrap();
    let linked = told(&mut feed).await;
    Arc::clone(&hub).read_repo_urls("w".into(), link).await;

    assert_eq!(linked.origin, RepoOrigin::Linked { path: "/repo".into(), url: roundhouse() });
    assert!(linked.rev > before.rev);
    assert_eq!(paths_read(&asked), ["/repo"]);
    assert_eq!(hub.records_list().await.unwrap().projects, [linked]);
    assert_eq!(to_read(&hub), [] as [String; 0]);
}

/// Its provider is `local`, so only where the workspace was placed tells the two apart.
#[tokio::test]
async fn a_worker_on_a_separate_filesystem_isnt_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    fetches_from_roundhouse(&asked);
    let separate = WorkspacePlacement {
        source: RepoSource::Clone { url: roundhouse().to_string() },
        environment: WorkerEnvironment::default(),
    };
    let workspace = Workspace { provider: "local".into(), ..protocol::fixtures::workspace("elsewhere") };
    hub.store.insert_workspace(&workspace, &separate, None).unwrap();

    let elsewhere = hub.ensure_worker(&workspace.id).await.unwrap();
    Arc::clone(&hub).read_repo_urls(workspace.id, elsewhere).await;

    assert!(hub.worker_here().await.is_none());
    assert_eq!(paths_read(&asked), [] as [String; 0]);
    assert_eq!(to_read(&hub), ["repo-r"]);
    let here = hub.ensure_worker(&"w".into()).await.unwrap();
    assert!(hub.worker_here().await.is_some_and(|link| Arc::ptr_eq(&link, &here)));
}

#[tokio::test]
async fn a_worker_that_doesnt_say_leaves_each_checkout_to_be_read_later() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    hub.store.add_project(&"r2".into(), &"repo-r2".into(), "second", "/second", 0).unwrap();
    let mut feed = hub.subscribe_feed();
    asked.on(|_: &ReadRepoUrl| Some(Err(ApiError::new(ErrorCode::Worker, "git couldn't read it"))));
    let link = hub.ensure_worker(&"w".into()).await.unwrap();
    waiting::task::wait("both to be refused", || paths_read(&asked).len() == 2).await;

    let never = |_: &ReadRepoUrl| Some(WorkerAnswer::Later(tokio::sync::oneshot::channel().1));
    asked.registry.on(never);
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    Arc::clone(&hub).read_repo_urls("w".into(), Arc::clone(&link)).await;
    let gave_up_after = started.elapsed();
    tokio::time::resume();

    assert_eq!(paths_read(&asked).len(), 4);
    // The clock rounds each wait up a little.
    assert!(gave_up_after < READ_WITHIN * 3, "{gave_up_after:?}");
    assert_eq!(to_read(&hub), ["repo-r", "repo-r2"], "neither was taken to have no address");
    fetches_from_roundhouse(&asked);
    Arc::clone(&hub).read_repo_urls("w".into(), link).await;
    let linked = [told(&mut feed).await, told(&mut feed).await];
    assert!(linked.iter().all(|repo| repo.origin.url() == Some(&roundhouse())), "{linked:?}");
}

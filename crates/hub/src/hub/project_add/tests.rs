use github::{Repositories, Script, StandIn};
use protocol::client::ErrorCode;
use protocol::client::github_repositories::RepositoryVisibility;
use protocol::client::records::{
    AddTo, GithubTarget, NewGithub, ProjectAdd, ProjectProgress, RepositoryChoice, RepositoryStep,
};
use protocol::model::{CloneSettings, GithubRepositoryName};
use protocol::worker::{RepoUrlReply, WorkerRequest, WorkerResponse};

use crate::hub::stand_in_workers::hub_with_stand_in_workers_reading;

#[tokio::test]
async fn overlapping_adds_with_the_same_request_id_and_a_later_retry_clone_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let repositories = Repositories::default();
    repositories.set("R_site", "example/site");
    let serving = StandIn::with(Script { repositories: Some(repositories), ..Script::default() }).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, |request| {
        let WorkerRequest::CloneRepository(clone) = request else { return None };
        Some(Ok(WorkerResponse::RepoUrl(RepoUrlReply { url: Some(clone.url.clone()) })))
    });
    let plan = ProjectAdd {
        client_request_id: "one".into(),
        project: AddTo::New { name: "Site".into() },
        repositories: vec![RepositoryChoice::Github { id: "R_site".into() }],
        clones: Some(CloneSettings { managed: false, folder: Some(dir.path().to_string_lossy().into_owned()) }),
    };
    let different = ProjectAdd { project: AddTo::New { name: "Another".into() }, ..plan.clone() };
    let other = ProjectAdd { client_request_id: "two".into(), clones: None, ..different.clone() };

    let (first, retry, conflict, independent) = tokio::join!(
        biased;
        hub.add_project(plan.clone()),
        hub.add_project(plan.clone()),
        hub.add_project(different),
        hub.add_project(other),
    );
    let added = first.unwrap();
    assert!(added.added.is_some(), "{added:?}");
    assert_eq!(added.steps, [RepositoryStep::Ready]);
    assert_eq!(retry.unwrap(), added);
    assert_eq!(conflict.unwrap_err().code, ErrorCode::Conflict);
    let independent = independent.unwrap().added.unwrap();
    assert_ne!(Some(independent), added.added);
    let progress = ProjectProgress { client_request_id: plan.client_request_id.clone(), cancel: false };
    assert!(hub.project_progress(&progress).steps.is_empty());
    assert_eq!(hub.add_project(plan).await.unwrap(), added);
    let clones = asked.requests(|request| {
        let WorkerRequest::CloneRepository(clone) = request else { return None };
        Some(std::path::PathBuf::from(&clone.path))
    });
    assert_eq!(clones, [dir.path().canonicalize().unwrap().join("site")]);
    assert_eq!(asked.workers_started(), 1);
    assert_eq!(asked.instances_destroyed(), 1);
}

#[tokio::test]
async fn qualifying_both_names_leaves_another_repositorys_own_name_free() {
    let dir = tempfile::tempdir().unwrap();
    let repositories = Repositories::default();
    repositories.set("R_left", "acme/api");
    repositories.set("R_right", "example/api");
    repositories.set("R_other", "example/Acme-api");
    let serving = StandIn::with(Script { repositories: Some(repositories), ..Script::default() }).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, |_| None);
    let plan = ProjectAdd {
        client_request_id: "services".into(),
        project: AddTo::New { name: "Services".into() },
        repositories: ["R_left", "R_right", "R_other"].map(|id| RepositoryChoice::Github { id: id.into() }).to_vec(),
        clones: None,
    };

    let project = hub.add_project(plan).await.unwrap().added.unwrap();

    let repos = hub.store.repositories_in(&project).unwrap();
    assert_eq!(repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["acme-api-1", "example-api", "Acme-api"]);
    assert_eq!(repos[2].short_name, None);
    assert_eq!(asked.workers_started(), 0);
}

#[tokio::test]
async fn the_owner_menu_keeps_the_first_login_for_a_shared_organization() {
    let dir = tempfile::tempdir().unwrap();
    let viewer = |name: &str| github::Answer::With {
        status: 200,
        headers: vec![],
        body: serde_json::json!({"data":{"viewer":{"id":name,"login":name,"organizations":{
            "nodes":[{"id":"O_1","login":"example","viewerCanCreateRepositories":true}],
            "pageInfo":{"hasNextPage":false}
        }}}})
        .to_string(),
    };
    let serving = StandIn::with(Script { graphql: vec![viewer("ada"), viewer("grace")], ..Script::default() }).await;
    let (hub, _) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, |_| None);
    let grace = crate::hub::tests::connect_github(&hub, 8, "grace", "g-token");
    let owners = hub.repository_owners().await.unwrap().owners;
    assert_eq!(owners.iter().map(|owner| owner.login.as_str()).collect::<Vec<_>>(), ["ada", "example", "grace"]);
    assert_eq!(owners[0].account, owners[1].account);
    assert_eq!(owners[2].account, grace);
}

#[tokio::test]
async fn a_retry_after_a_failed_clone_uses_the_repository_just_created() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use protocol::client::ApiError;

    let dir = tempfile::tempdir().unwrap();
    let repositories = Repositories::default();
    repositories.viewer("a-token", "ada");
    let serving = StandIn::with(Script { repositories: Some(repositories.clone()), ..Script::default() }).await;
    let first = AtomicBool::new(true);
    let (hub, _) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, move |request| {
        let WorkerRequest::CloneRepository(clone) = request else { return None };
        if first.swap(false, Ordering::Relaxed) {
            Some(Err(ApiError::new(ErrorCode::Worker, "Couldn't clone.")))
        } else {
            Some(Ok(WorkerResponse::RepoUrl(RepoUrlReply { url: Some(clone.url.clone()) })))
        }
    });
    let account = hub.repository_owners().await.unwrap().owners[0].account.clone();
    let mut plan = ProjectAdd {
        client_request_id: "make".into(),
        project: AddTo::New { name: "Notes".into() },
        repositories: vec![RepositoryChoice::NewGithub {
            create: NewGithub {
                account,
                repository: GithubRepositoryName::named("ada/notes"),
                visibility: RepositoryVisibility::Private,
            },
        }],
        clones: Some(CloneSettings { managed: false, folder: Some(dir.path().to_string_lossy().into_owned()) }),
    };
    let mut bad = plan.clone();
    bad.repositories.push(RepositoryChoice::Github { id: "missing".into() });
    assert!(hub.add_project(bad).await.unwrap().added.is_none());
    assert!(!repositories.exists("ada/notes"));
    let failed = hub.add_project(plan.clone()).await.unwrap();
    assert!(failed.added.is_none() && repositories.exists("ada/notes"), "{failed:?}");
    let [(0, RepositoryChoice::Github { id })] = failed.prepared.as_slice() else { panic!("{failed:?}") };
    plan.repositories[0] = RepositoryChoice::Github { id: id.clone() };
    plan.client_request_id = "retry".into();
    let added = hub.add_project(plan).await.unwrap();
    assert!(added.added.is_some(), "{added:?}");
}

#[tokio::test]
async fn a_folder_and_a_new_repository_cannot_claim_the_same_github_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("folder");
    std::fs::create_dir(&path).unwrap();
    let path = path.to_string_lossy().into_owned();
    let repositories = Repositories::default();
    repositories.viewer("a-token", "ada");
    let serving = StandIn::with(Script { repositories: Some(repositories.clone()), ..Script::default() }).await;
    let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, |_| None);
    let account = hub.repository_owners().await.unwrap().owners[0].account.clone();
    let create = |name| NewGithub {
        account: account.clone(),
        repository: GithubRepositoryName::named(name),
        visibility: RepositoryVisibility::Public,
    };
    let mut plan = ProjectAdd {
        client_request_id: "both".into(),
        project: AddTo::New { name: "Notes".into() },
        repositories: vec![
            RepositoryChoice::SetUpFolder {
                path: path.clone(),
                initialize: true,
                repository: None,
                github: Some(GithubTarget::New { create: create("ada/Notes") }),
            },
            RepositoryChoice::NewGithub { create: create("ada/notes") },
        ],
        clones: None,
    };
    assert!(hub.add_project(plan.clone()).await.unwrap().added.is_none());
    assert!(!repositories.exists("ada/Notes"));
    let writes = || {
        asked.requests(|request| {
            if let WorkerRequest::InitRepository(init) = request {
                assert!(init.existing);
                return Some((init.path.clone(), None));
            }
            let WorkerRequest::LinkRepository(link) = request else { return None };
            Some((link.path.clone(), Some(link.url.to_string())))
        })
    };
    assert!(writes().is_empty());
    plan.repositories.pop();
    plan.client_request_id = "one".into();
    let added = hub.add_project(plan).await.unwrap();
    assert!(added.added.is_some(), "{added:?}");
    assert_eq!(writes(), [(path.clone(), None), (path, Some("https://github.com/ada/Notes".into()))]);
}

#[tokio::test]
async fn disconnecting_while_an_earlier_row_runs_prevents_creation() {
    use std::sync::{Arc, OnceLock};

    let dir = tempfile::tempdir().unwrap();
    let repositories = Repositories::default();
    repositories.viewer("a-token", "ada");
    let serving = StandIn::with(Script { repositories: Some(repositories.clone()), ..Script::default() }).await;
    let disconnect = Arc::new(OnceLock::<Box<dyn Fn() + Send + Sync>>::new());
    let during_init = Arc::clone(&disconnect);
    let (hub, _) = hub_with_stand_in_workers_reading(dir.path(), &serving.api(), false, move |request| {
        if matches!(request, WorkerRequest::InitRepository(_)) {
            during_init.get().unwrap()();
        }
        None
    });
    let account = hub.repository_owners().await.unwrap().owners[0].account.clone();
    let login = account.clone();
    let weak = Arc::downgrade(&hub);
    disconnect.get_or_init(|| {
        Box::new(move || {
            let hub = weak.upgrade().unwrap();
            hub.github_logins.disconnect(&login, hub.now_ms()).unwrap();
        })
    });
    let plan = ProjectAdd {
        client_request_id: "disconnect".into(),
        project: AddTo::New { name: "Notes".into() },
        repositories: vec![
            RepositoryChoice::NewLocal { name: "first".into() },
            RepositoryChoice::NewGithub {
                create: NewGithub {
                    account,
                    repository: GithubRepositoryName::named("ada/notes"),
                    visibility: RepositoryVisibility::Private,
                },
            },
        ],
        clones: Some(CloneSettings { managed: true, folder: Some(dir.path().to_string_lossy().into_owned()) }),
    };
    let failed = hub.add_project(plan).await.unwrap();
    assert!(!repositories.exists("ada/notes"));
    assert!(matches!(&failed.steps[..], [RepositoryStep::Ready, RepositoryStep::Failed { .. }]), "{failed:?}");
}

#[tokio::test]
async fn a_refused_project_transaction_keeps_the_creation_for_replay() {
    use crate::hub::stand_in_workers::hub_with_stand_in_workers;
    use crate::store::operations::{Operation, Saved};

    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let database = rusqlite::Connection::open(dir.path().join("hub.db")).unwrap();
    database
        .execute_batch("CREATE TRIGGER broken BEFORE INSERT ON projects BEGIN SELECT RAISE(ABORT, 'broken'); END")
        .unwrap();
    let plan = ProjectAdd {
        client_request_id: "transaction".into(),
        project: AddTo::New { name: "Notes".into() },
        repositories: vec![RepositoryChoice::NewLocal { name: "notes".into() }],
        clones: Some(CloneSettings { managed: true, folder: Some(dir.path().to_string_lossy().into_owned()) }),
    };
    let operation = Operation::new([1; 32], [2; 32]);
    let failed = operation.run(hub.add_project(plan.clone())).await.unwrap();

    assert_eq!(hub.store.project_added(&plan.client_request_id).unwrap(), None);
    assert!(matches!(&failed.steps[..], [RepositoryStep::Failed { .. }]), "{failed:?}");
    let path = dir.path().canonicalize().unwrap().join("notes").to_string_lossy().into_owned();
    assert_eq!(failed.prepared, [(0, RepositoryChoice::Folder { path })]);
    assert_eq!(hub.recorded(operation).await.unwrap(), Some(Saved::Prepared(failed)));
}

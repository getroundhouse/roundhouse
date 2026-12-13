use github::{Repositories, Script, StandIn};
use protocol::client::ErrorCode;
use protocol::client::records::{AddTo, ProjectAdd, ProjectProgress, RepositoryChoice, RepositoryStep};
use protocol::model::CloneSettings;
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

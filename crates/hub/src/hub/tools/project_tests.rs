//! A chat's agent reads the project its workspace is in, with the repository the workspace is made from.

use std::collections::BTreeMap;

use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::model::{GithubRepositoryName, Linking, RepoOrigin, RepoUrl, Repository, Rev, Workspace, WorkspaceId};
use protocol::worker::{AskReply, ProjectRead, RepositoryRead, WorkerAsk};

use super::super::Hub;
use crate::hub::read_and_linked;
use crate::hub::tests::hub_in;
use crate::store::WorkspacePlacement;
use crate::worker_link::WorkerLink;

/// Adds `api` to the project `r` after its first repository, as a checkout with no address.
fn add_api(hub: &Hub) {
    let plan = ProjectAdd {
        client_request_id: "api".into(),
        project: AddTo::Existing { id: "r".into() },
        repositories: vec![RepositoryChoice::Folder { path: "/api".into() }],
        clones: None,
    };
    let api = Repository {
        id: "api".into(),
        project_id: "r".into(),
        name: "api".into(),
        detached: false,
        short_name: None,
        origin: RepoOrigin::Checkout { path: "/api".into() },
        link: Linking::NoAddress,
        rev: Rev::default(),
    };
    hub.store.finish_project(&plan, &"r".into(), &[api], &BTreeMap::new()).unwrap();
}

fn repository(name: &str, github: Option<&'static str>, asking: bool) -> RepositoryRead {
    RepositoryRead { name: name.into(), github: github.map(GithubRepositoryName::named), asking }
}

/// `w` is made naming no repository, which the store takes as its project's first.
#[tokio::test]
async fn an_agent_reads_its_projects_repositories_in_order_with_the_one_its_workspace_is_in() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    read_and_linked(&hub, &RepoUrl::try_from("https://github.com/getroundhouse/web".to_owned()).unwrap());
    add_api(&hub);
    let (w, link) = (WorkspaceId::from("w"), WorkerLink::unconnected());
    let ask = || hub.answer_ask(&w, &link, "s".into(), WorkerAsk::ReadProject);

    let naming_none = ask().await.unwrap();
    let workspace = hub.store.get_workspace(&w).unwrap();
    hub.store.seed_update_workspace(&Workspace { repository_id: Some("api".into()), ..workspace }).unwrap();
    let in_api = ask().await.unwrap();

    let project =
        |repositories| AskReply::ProjectRead(ProjectRead { images: Vec::new(), name: "repo".into(), repositories });
    let web = Some("getroundhouse/web");
    assert_eq!(in_api, project(vec![repository("repo", web, false), repository("api", None, true)]));
    assert_eq!(
        naming_none,
        project(vec![repository("repo", web, true), repository("api", None, false)]),
        "a workspace made naming no repository is in the first"
    );
}

#[tokio::test]
async fn an_agent_reads_only_the_project_its_workspace_is_in() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let v = Workspace { project_id: "site".into(), ..protocol::fixtures::workspace("v") };
    hub.store.insert_workspace(&v, &WorkspacePlacement::local_checkout("/site"), None).unwrap();

    let read = hub.project_for_agent(&"v".into()).await.unwrap();

    assert_eq!(
        read,
        ProjectRead { images: Vec::new(), name: "site".into(), repositories: vec![repository("site", None, true)] }
    );
}

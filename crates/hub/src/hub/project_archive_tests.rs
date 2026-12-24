use protocol::client::records::{
    AddTo, ArchiveChange, ChangeArchive, ChangeProject, ProjectAdd, ProjectChange, RepositoryChoice,
};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Linking, Project, ProjectId, RepoOrigin, Repository, RepositoryId, Rev, WorkspaceStatus};
use protocol::worker::{RemoveProjectClones, WorkerRequest};

use super::{Hub, RepositoryUnlinked, WorkspacePullRequest};
use crate::hub::stand_in_workers::{a_chat, a_turn, answering_first, hub_with_stand_in_workers};

#[tokio::test]
async fn archived_projects_keep_history_and_only_an_archived_project_can_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    hub.store.workspace_ready(&"w".into(), "/ws/alder", &"alder".into(), "origin/main").unwrap();
    let (w, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, protocol::prompt::Prompt::new("first message"), None).await;
    let id = w.project_id.clone();
    let change = |expected, change| ChangeProject { id: id.clone(), expected, change };
    let current = hub.store.get_project(&id).unwrap();
    let refused = hub.change_project(change(current.rev, ProjectChange::Delete)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);

    let archived = hub.change_project(change(current.rev, ProjectChange::Archive { force: true })).await.unwrap();
    assert!(archived.archived_at_ms.is_some());
    assert!(hub.store.list_projects().unwrap().is_empty());
    assert_eq!(hub.store.get_workspace(&w.id).unwrap().status, WorkspaceStatus::Archived);
    assert!(hub.store.get_session(&chat.id).is_ok());
    assert_eq!(hub.workspace_restore(w.id.clone()).await.unwrap_err().code, ErrorCode::Conflict);

    let restored = hub.change_project(change(archived.rev, ProjectChange::Restore)).await.unwrap();
    assert!(restored.archived_at_ms.is_none());
    assert_eq!(hub.store.get_workspace(&w.id).unwrap().status, WorkspaceStatus::Archived);
    let next = hub.change_project(change(restored.rev, ProjectChange::Archive { force: false })).await.unwrap();
    assert_eq!(
        hub.change_project(change(archived.rev, ProjectChange::Delete)).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    let repo = w.repository_id.as_ref().unwrap();
    let said = protocol::model::OwnPullRequestSaid { pull_request: None };
    hub.observation_read::<WorkspacePullRequest>(w.id.clone(), said, hub.now_ms()).await;
    hub.observation_read::<RepositoryUnlinked>(repo.clone(), protocol::model::Unlinked::NoAccount, hub.now_ms()).await;
    let cached = || {
        (
            hub.observations.value_of::<WorkspacePullRequest>(&w.id).is_some(),
            hub.observations.value_of::<RepositoryUnlinked>(repo).is_some(),
        )
    };
    assert_eq!(cached(), (true, true));
    hub.change_project(change(next.rev, ProjectChange::Delete)).await.unwrap();
    assert_eq!(cached(), (false, false));
    assert!(hub.store.get_project(&id).is_err());
    assert!(hub.store.get_workspace(&w.id).is_err());
    assert!(hub.store.get_session(&chat.id).is_err());
}

fn site(hub: &Hub, id: &str, names: &[&str]) -> Project {
    let id = ProjectId::from(id);
    let repos = names
        .iter()
        .map(|name| Repository {
            id: format!("{id}-{name}").into(),
            name: name.to_string(),
            project_id: id.clone(),
            detached: false,
            short_name: None,
            origin: RepoOrigin::Checkout { path: format!("/{name}") },
            link: Linking::NoAddress,
            rev: Rev::default(),
        })
        .collect::<Vec<_>>();
    let plan = ProjectAdd {
        client_request_id: format!("add-{id}").into(),
        project: AddTo::New { name: id.to_string() },
        repositories: names.iter().map(|name| RepositoryChoice::Folder { path: format!("/{name}") }).collect(),
        clones: None,
    };
    hub.store.finish_project(&plan, &id, &repos, &std::collections::BTreeMap::new()).unwrap().project
}

fn removing(project: &Project, id: &RepositoryId) -> ProjectAdd {
    ProjectAdd {
        client_request_id: format!("remove-{id}").into(),
        project: AddTo::Edit { id: project.id.clone(), expected: project.rev, remove: vec![id.clone()], force: false },
        repositories: vec![],
        clones: None,
    }
}

#[tokio::test]
async fn removing_only_archives_affected_workspaces_and_restoring_reconnects_the_original_repository() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let project = site(&hub, "site", &["web", "api"]);
    let web = RepositoryId::from("site-web");
    let make = |id: RepositoryId| hub.make_workspace(project.id.clone(), Some(id), None, None, None, None);
    let changed = make(web.clone()).await.unwrap();
    let other = make("site-api".into()).await.unwrap();
    // Recording the setup outcome can change an archived workspace's revision, which restore and delete both check.
    hub.wait_for_setup(&changed.id).await;
    hub.wait_for_setup(&other.id).await;

    hub.add_project(removing(&project, &web)).await.unwrap();

    let archived = hub.workspace(&changed.id).await.unwrap();
    assert_eq!(archived.status, WorkspaceStatus::Archived);
    assert_eq!(hub.workspace(&other.id).await.unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(make(web.clone()).await.unwrap_err().code, ErrorCode::NotFound);
    let current = hub.store.get_project(&project.id).unwrap();
    assert_eq!(current.origin.checkout(), Some("/api"));
    let last = hub.add_project(removing(&current, &"site-api".into())).await.unwrap_err();
    assert_eq!(last.code, ErrorCode::InvalidRequest);
    assert_eq!(hub.workspace(&other.id).await.unwrap().status, WorkspaceStatus::Ready);

    let away = hub
        .change_project(ChangeProject {
            id: current.id,
            expected: current.rev,
            change: ProjectChange::Archive { force: true },
        })
        .await
        .unwrap();
    let restored = hub
        .change_archive(ChangeArchive {
            id: changed.id,
            expected: archived.rev,
            change: ArchiveChange::Restore { project: away.rev, repository: Some(web.clone()) },
        })
        .await
        .unwrap();
    assert_eq!(restored.status, WorkspaceStatus::Ready);
    assert_eq!(restored.repository_id, Some(web));
    assert_eq!(hub.project_repositories(&project.id).await.unwrap().len(), 2);
    let untouched = hub.workspace(&other.id).await.unwrap();
    assert_eq!(untouched.status, WorkspaceStatus::Archived);
    hub.change_archive(ChangeArchive { id: other.id.clone(), expected: untouched.rev, change: ArchiveChange::Delete })
        .await
        .unwrap();
    assert_eq!(hub.workspace(&other.id).await.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(hub.workspace(&restored.id).await.unwrap().status, WorkspaceStatus::Ready);
}

#[tokio::test]
async fn an_unreadable_worktree_warns_before_any_archive_and_a_retry_skips_completed_work() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let project = site(&hub, "site", &["web"]);
    let make = || hub.workspace_create(project.id.clone(), None, None, None);
    let _first = make().await.unwrap();
    let _second = make().await.unwrap();
    let rows =
        hub.workspace_list(true).await.unwrap().into_iter().filter(|w| w.project_id == project.id).collect::<Vec<_>>();
    let [first, second] = rows.as_slice() else { panic!("two workspaces") };
    let archive = |force| {
        hub.change_project(ChangeProject {
            id: project.id.clone(),
            expected: project.rev,
            change: ProjectChange::Archive { force },
        })
    };
    answering_first(&hub, &second.id, &asked, |request| {
        matches!(request, WorkerRequest::GitStatus(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "unreadable")))
    });
    assert_eq!(archive(false).await.unwrap_err().code, ErrorCode::NeedsForce);
    assert_eq!(hub.workspace(&first.id).await.unwrap().status, WorkspaceStatus::Ready);
    answering_first(&hub, &second.id, &asked, |request| {
        matches!(request, WorkerRequest::RemoveWorkspace(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "busy")))
    });
    assert_eq!(archive(true).await.unwrap_err().code, ErrorCode::Worker);
    assert_eq!(hub.workspace(&first.id).await.unwrap().status, WorkspaceStatus::Archived);
    assert_eq!(hub.workspace(&second.id).await.unwrap().status, WorkspaceStatus::Ready);
    assert!(hub.store.get_project(&project.id).unwrap().archived_at_ms.is_none());
    answering_first(&hub, &second.id, &asked, |_| None);
    assert!(archive(true).await.unwrap().archived_at_ms.is_some());
}

#[tokio::test]
async fn confirming_discard_includes_a_workspace_restored_since_the_warning() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let project = site(&hub, "site", &["web"]);
    let make = || hub.workspace_create(project.id.clone(), None, None, None);
    let first = make().await.unwrap();
    let other = make().await.unwrap();
    hub.wait_for_setup(&other.id).await;
    hub.workspace_archive(other.id.clone(), false).await.unwrap();

    answering_first(&hub, &first.id, &asked, |request| {
        matches!(request, WorkerRequest::GitStatus(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "unreadable")))
    });
    let archive = |force| {
        hub.change_project(ChangeProject {
            id: project.id.clone(),
            expected: project.rev,
            change: ProjectChange::Archive { force },
        })
    };
    assert_eq!(archive(false).await.unwrap_err().code, ErrorCode::NeedsForce);
    hub.workspace_restore(other.id.clone()).await.unwrap();
    archive(true).await.unwrap();
    for id in [first.id, other.id] {
        assert_eq!(hub.workspace(&id).await.unwrap().status, WorkspaceStatus::Archived);
    }
}

#[tokio::test]
async fn each_project_removes_its_own_clones_and_the_last_one_removes_the_old_shared_clone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let url = protocol::model::RepoUrl::try_from("https://example.invalid/shared.git".to_owned()).unwrap();
    let add = |name: &str| {
        let id = ProjectId::from(name);
        let plan = ProjectAdd {
            client_request_id: name.into(),
            project: AddTo::New { name: name.into() },
            clones: None,
            repositories: vec![RepositoryChoice::Github { id: "shared".into() }],
        };
        let repo = Repository {
            id: format!("repo-{name}").into(),
            project_id: id.clone(),
            name: "shared".into(),
            detached: false,
            short_name: None,
            origin: RepoOrigin::Remote { url: url.clone() },
            link: Linking::NoAddress,
            rev: Rev::default(),
        };
        hub.store.finish_project(&plan, &id, &[repo], &std::collections::BTreeMap::new()).unwrap().project
    };
    let projects = [add("a"), add("b")];
    for project in &projects {
        let workspace = protocol::model::Workspace {
            project_id: project.id.clone(),
            repository_id: Some(format!("repo-{}", project.id).into()),
            status: WorkspaceStatus::Archived,
            archived_at_ms: Some(1),
            ..protocol::fixtures::workspace(&format!("old-{}", project.id))
        };
        let placement = crate::store::WorkspacePlacement {
            source: protocol::worker::RepoSource::Clone { url: url.as_str().to_owned() },
            environment: protocol::provider::WorkerEnvironment::HUB_MACHINE,
        };
        hub.store.insert_workspace(&workspace, &placement, None).unwrap().unwrap();
    }
    let mut expected = vec![];
    for (index, project) in projects.into_iter().enumerate() {
        let id = project.id;
        let away = hub
            .change_project(ChangeProject {
                id: id.clone(),
                expected: project.rev,
                change: ProjectChange::Archive { force: false },
            })
            .await
            .unwrap();
        hub.change_project(ChangeProject { id, expected: away.rev, change: ProjectChange::Delete }).await.unwrap();
        let removed = asked.requests(|request| {
            let WorkerRequest::RemoveProjectClones(r) = request else { return None };
            Some(r.clone())
        });
        expected.push(RemoveProjectClones { folders: vec![], project_id: away.id, legacy: vec![url.clone(); index] });
        assert_eq!(removed, expected);
    }
}

#[tokio::test]
async fn a_machine_image_build_prevents_deletion_and_an_archive_cannot_start_another_build() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let project = site(&hub, "site", &["web"]);
    let machine = "local".into();
    let image = "building".into();
    let id = project.id;
    hub.store.base_image_building(&image, &id, &machine).unwrap();
    let before = hub.store.get_project(&id).unwrap();
    let archived = hub.store.set_archived(&id, before.rev, true).unwrap();
    assert!(hub.store.base_image_building(&"another".into(), &id, &machine).is_err());
    assert!(hub.store.delete_project(&id, archived.rev).is_err());
    hub.store.base_image_built(&image, &std::collections::BTreeMap::new(), None).unwrap();
    let finished = hub.store.get_project(&id).unwrap();
    let (_, gone, _) = hub.store.delete_project(&id, finished.rev).unwrap();
    assert_eq!(gone.instances, [(machine, image)]);
}

#[tokio::test]
async fn readding_a_checkout_with_the_same_remote_uses_the_folder_chosen_this_time() {
    use protocol::worker::{RepoUrlReply, WorkerResponse};

    use crate::hub::stand_in_workers::hub_whose_stand_ins_answer_first;
    use crate::hub::tests::described;

    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_whose_stand_ins_answer_first(dir.path(), vec![described()], |request| {
        let WorkerRequest::ReadRepoUrl(_) = request else { return None };
        let url = protocol::model::RepoUrl::try_from("https://example.invalid/site.git".to_owned()).unwrap();
        Some(Ok(WorkerResponse::RepoUrl(RepoUrlReply { url: Some(url) })))
    });
    let id = site(&hub, "site", &["api"]).id;
    let folder = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.join(".git")).unwrap();
        path.canonicalize().unwrap().to_string_lossy().into_owned()
    };
    let add = |request: &str, path: String| {
        hub.add_project(ProjectAdd {
            client_request_id: request.into(),
            project: AddTo::Existing { id: id.clone() },
            repositories: vec![RepositoryChoice::Folder { path }],
            clones: None,
        })
    };
    assert!(add("first", folder("old")).await.unwrap().added.is_some());
    let repo = hub.project_repositories(&id).await.unwrap().pop().unwrap();
    let project = hub.store.get_project(&id).unwrap();
    hub.add_project(removing(&project, &repo.id)).await.unwrap();
    let chosen = folder("new");
    assert!(add("second", chosen.clone()).await.unwrap().added.is_some());
    let w = hub.make_workspace(id, Some(repo.id), None, None, None, None).await.unwrap();
    assert_eq!(hub.store.workspace_placement(&w.id).unwrap().source.checkout(), Some(chosen.as_str()));
}

#[tokio::test]
async fn deleting_a_project_removes_its_private_server_from_clients_and_workers() {
    use protocol::client::HubNotice;
    use protocol::model::RecordKey;

    use crate::tool_servers::tests::{add_to_project, with_key};

    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let id = site(&hub, "site", &["web"]).id;
    let server = add_to_project(&hub.tool_servers, "site", with_key("docs", "Docs", "Bearer example")).unwrap().server;
    let before = hub.store.get_project(&id).unwrap();
    let archived = hub
        .change_project(ChangeProject {
            id: id.clone(),
            expected: before.rev,
            change: ProjectChange::Archive { force: false },
        })
        .await
        .unwrap();
    assert!(hub.tool_servers.sent_server(&server.id, &id).is_some());

    let mut feed = hub.subscribe_feed();
    hub.change_project(ChangeProject { id: id.clone(), expected: archived.rev, change: ProjectChange::Delete })
        .await
        .unwrap();

    assert!(hub.store.tool_server(&server.id).unwrap().is_none());
    assert!(hub.tool_servers.sent_server(&server.id, &id).is_none());
    let removed = std::iter::from_fn(|| feed.try_recv().ok()).any(|notice| {
        matches!(notice.as_ref(), HubNotice::Removed { record: RecordKey::ToolServer { id }, rev }
            if id == &server.id && rev > &server.rev)
    });
    assert!(removed);
}

use std::sync::Arc;

use protocol::client::chats::{ChatCreate, ChatRefusal, InitialSettings};
use protocol::client::comments::CommentAdd;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{AgentKind, ClientRequestId, DiffSide, RecordKey, SetupStatus, Workspace, WorkspaceStatus};
use protocol::worker::{PrepareWorkspace, RepoSource, WorktreeFolder};

use crate::hub::stand_in_workers::hub_with_stand_in_workers;

#[tokio::test]
async fn a_workspace_is_ready_where_its_worker_made_the_worktree_it_was_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());

    let made = hub.workspace_create("r".into(), Some("birch".into()), Some("origin/next".into()), None).await.unwrap();

    let asked_for = PrepareWorkspace {
        repo_name: "repo".to_string(),
        source: RepoSource::Checkout { path: "/repo".to_string() },
        workspace_name: "birch".to_string(),
        branch: "birch/start".into(),
        base_ref: Some("origin/next".to_string()),
        folder: WorktreeFolder::Workspace,
    };
    assert_eq!(asked.requests::<PrepareWorkspace>(), [asked_for]);
    assert_eq!(
        (made.status, made.path.as_deref(), made.branch.as_str(), made.base_ref.as_deref()),
        (WorkspaceStatus::Ready, Some("/ws/birch"), "birch/start", Some("origin/next"))
    );
    assert_eq!(hub.workspace(&made.id).await.unwrap().path.as_deref(), Some("/ws/birch"), "as its record says");
}

#[tokio::test]
async fn a_workspace_that_cant_be_made_is_announced_on_its_way_and_then_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.on(|_: &PrepareWorkspace| Some(Err(ApiError::new(ErrorCode::Worker, "the repository has gone"))));
    let mut feed = hub.subscribe_feed();

    let refused = hub.workspace_create("r".into(), Some("doomed".into()), None, None).await.map_err(|e| e.code);

    let told: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok().map(Arc::unwrap_or_clone))
        .filter(|notice| matches!(notice, HubNotice::Workspace(_) | HubNotice::Removed { .. }))
        .collect();
    let [HubNotice::Workspace(making), HubNotice::Removed { record, rev }] = told.as_slice() else {
        panic!("the workspace on its way, then its removal: {told:?}")
    };
    assert_eq!(refused.err(), Some(ErrorCode::Worker));
    assert_eq!((making.name.as_str(), making.status), ("doomed", WorkspaceStatus::Creating));
    assert_eq!(record, &RecordKey::Workspace { id: making.id.clone() });
    assert!(*rev > making.rev, "{rev:?} after {:?}", making.rev);
    assert!(hub.workspace_list(true).await.unwrap().iter().all(|workspace| workspace.id != making.id));
}

/// Each is told as it happens, so every client shows the workspace on its way and setting up.
#[tokio::test]
async fn a_workspace_is_announced_on_its_way_then_ready_then_as_its_setup_runs_and_finishes() {
    use SetupStatus::{NotStarted, Running, Succeeded};
    use WorkspaceStatus::{Creating, Ready};
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let mut feed = hub.subscribe_feed();

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();

    let mut told: Vec<Workspace> = Vec::new();
    while told.last().is_none_or(|it| it.setup != Succeeded) {
        let notice =
            waiting::task::for_signal(format!("timed out waiting for its setup to finish, told {told:?}"), feed.recv())
                .await;
        if let HubNotice::Workspace(it) = Arc::unwrap_or_clone(notice.unwrap())
            && it.id == made.id
        {
            told.push(it);
        }
    }
    let shown: Vec<_> = told.iter().map(|it| (it.status, it.setup)).collect();
    assert_eq!(shown, [(Creating, NotStarted), (Ready, NotStarted), (Ready, Running), (Ready, Succeeded)]);
    for (last, next) in told.iter().zip(&told[1..]) {
        assert!(next.rev > last.rev, "a copy no newer than the last: {next:?}");
    }
}

/// Here the workspace has been archived since, where a new chat is refused.
#[tokio::test]
async fn a_request_sent_again_gets_what_it_made_however_things_have_changed_since() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let a_workspace = || hub.workspace_create("r".into(), None, None, Some("a workspace".into()));
    let workspace = a_workspace().await.unwrap();
    let client = crate::hub::tests::chats(&hub);
    let a_chat = || ChatCreate {
        id: crate::hub::new_id().into(),
        request_id: crate::hub::new_id().into(),
        workspace_id: workspace.id.clone(),
        agent: AgentKind::Claude,
        settings: InitialSettings::default(),
    };
    let a_comment = || {
        let request = Some(ClientRequestId::from("a comment"));
        hub.comment_add(CommentAdd {
            workspace_id: workspace.id.clone(),
            path: "a.txt".into(),
            side: DiffSide::New,
            line: 1,
            range: None,
            text: "Rename this".into(),
            client_request_id: request,
        })
    };
    let chat = a_chat();
    client.create(chat.clone()).await.unwrap().unwrap();
    let comment = a_comment().await.unwrap();
    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();

    let workspace_again = a_workspace().await.unwrap();
    client.create(chat.clone()).await.unwrap().unwrap();
    let comment_again = a_comment().await.unwrap();

    assert_eq!((&workspace_again.id, workspace_again.status), (&workspace.id, WorkspaceStatus::Archived));
    assert_eq!(hub.store.chats(&workspace.id).unwrap().into_iter().map(|chat| chat.id).collect::<Vec<_>>(), [chat.id]);
    assert_eq!(comment_again.id, comment.id, "the comment it added");
    assert_eq!(hub.comment_list(workspace.id.clone()).await.unwrap().len(), 1, "and no second comment");
    assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1, "its worker wasn't asked for a second worktree");
    let another = client.create(a_chat()).await.unwrap();
    assert!(matches!(another, Err(ChatRefusal::Conflict(_))), "a new one is checked, and refused");
}

#[tokio::test]
async fn each_workspace_uses_its_repository_but_names_are_taken_across_the_project() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    use protocol::model::{Linking, RepoOrigin, Repository, Rev};
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let plan = ProjectAdd {
        client_request_id: "both".into(),
        project: AddTo::New { name: "Site".into() },
        repositories: vec![
            RepositoryChoice::Folder { path: "/web".into() },
            RepositoryChoice::Folder { path: "/api".into() },
        ],
        clones: None,
    };
    let repos = ["web", "api"].map(|name| Repository {
        id: name.into(),
        project_id: "site".into(),
        name: name.into(),
        detached: false,
        short_name: None,
        origin: RepoOrigin::Checkout { path: format!("/{name}") },
        link: Linking::NoAddress,
        rev: Rev::default(),
    });
    let added = hub.store.finish_project(&plan, &"site".into(), &repos, &std::collections::BTreeMap::new()).unwrap();
    assert_eq!(added.project.origin, repos[0].origin);
    let again =
        hub.store.finish_project(&plan, &"different".into(), &repos, &std::collections::BTreeMap::new()).unwrap();
    assert_eq!(again.repositories, added.repositories);
    assert_eq!(again.project, added.project);

    let make = |repo: &str, name: &str| {
        hub.make_workspace("site".into(), Some(repo.into()), Some(name.into()), None, None, None)
    };
    assert!(make("r", "wrong").await.is_err());
    let web = make("web", "cedar").await.unwrap();
    assert_eq!(make("api", "cedar").await.unwrap_err().code, ErrorCode::NameTaken);
    let api = make("api", "birch").await.unwrap();
    assert_eq!(web.project_id, api.project_id);
    assert_eq!(hub.repo_of(&web).await.unwrap(), added.repositories[0]);
    assert_eq!(hub.repo_of(&api).await.unwrap(), added.repositories[1]);
    let requests = asked.requests::<PrepareWorkspace>();
    assert_eq!(requests.len(), 2);
    for (request, repo, branch) in [(&requests[0], "web", "cedar/start"), (&requests[1], "api", "birch/start")] {
        assert_eq!(request.repo_name, repo);
        assert_eq!(request.source, RepoSource::Checkout { path: format!("/{repo}") });
        assert_eq!(request.branch.as_str(), branch);
    }
}

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::settings::Settings;
use protocol::client::comments::CommentAdd;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{
    AgentKind, Branch, Branches, ClientRequestId, DiffSide, Head, ObservationKey, RecordKey, SetupStatus, Workspace,
    WorkspaceId, WorkspaceStatus,
};
use protocol::worker::{
    PrepareWorkspace, RepoSource, SetupDone, WorkerRequest, WorkerResponse, WorktreeFolder, WorktreeThereReply,
};

use crate::hub::stand_in_workers::{hub_whose_stand_ins_answer_first, hub_with_stand_in_workers};
use crate::hub::tests::{described, hub_looking_often, serving};
use crate::hub::{WorkspaceBranches, WorkspaceWorkerBuild};
use crate::store::{Ended, Move};
use crate::timers::Timers;
use crate::worker_link::WorkerLink;

fn worktree_asked_for(request: &WorkerRequest) -> Option<PrepareWorkspace> {
    let WorkerRequest::PrepareWorkspace(prepare) = request else { return None };
    Some(prepare.clone())
}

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
    assert_eq!(asked.requests(worktree_asked_for), [asked_for]);
    assert_eq!(
        (made.status, made.path.as_deref(), made.branch.as_str(), made.base_ref.as_deref()),
        (WorkspaceStatus::Ready, Some("/ws/birch"), "birch/start", Some("origin/next"))
    );
    assert_eq!(hub.workspace(&made.id).await.unwrap().path.as_deref(), Some("/ws/birch"), "as its record says");
}

#[tokio::test]
async fn a_workspace_that_cant_be_made_is_announced_on_its_way_and_then_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_whose_stand_ins_answer_first(dir.path(), vec![described()], |request| {
        let WorkerRequest::PrepareWorkspace(_) = request else { return None };
        Some(Err(ApiError::new(ErrorCode::Worker, "the repository has gone")))
    });
    let mut feed = hub.subscribe_feed();

    let refused = hub.workspace_create("r".into(), Some("doomed".into()), None, None).await.map_err(|e| e.code);

    let told: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone))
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
    let a_chat = |request: &str| {
        let (unchanged, request) = (Settings::default(), ClientRequestId::from(request));
        hub.session_create(workspace.id.clone(), AgentKind::Claude, unchanged, Some(request))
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
    let chat = a_chat("a chat").await.unwrap();
    let comment = a_comment().await.unwrap();
    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();

    let (workspace_again, chat_again) = (a_workspace().await.unwrap(), a_chat("a chat").await.unwrap());
    let comment_again = a_comment().await.unwrap();

    assert_eq!((&workspace_again.id, workspace_again.status), (&workspace.id, WorkspaceStatus::Archived));
    assert_eq!(chat_again.id, chat.id);
    assert_eq!(comment_again.id, comment.id, "the comment it added");
    assert_eq!(hub.comment_list(workspace.id.clone()).await.unwrap().len(), 1, "and no second comment");
    assert_eq!(asked.requests(worktree_asked_for).len(), 1, "its worker wasn't asked for a second worktree");
    let another = a_chat("another chat").await.map_err(|refused| refused.code);
    assert_eq!(another.err(), Some(ErrorCode::Conflict), "a new one is checked, and refused");
}

/// The hub records what the worker says, even with the worktree's folder there, which git makes before it has finished
/// with it. One the worker can't say of is put back as it was. Then its worker is dealt with as the workspace now is,
/// and each is asked once.
#[tokio::test]
async fn a_move_cut_short_is_settled_by_whether_its_worker_says_the_worktree_is_there() {
    use WorkspaceStatus::{Archived, Ready};
    let there = |there| Ok(WorkerResponse::WorktreeThere(WorktreeThereReply { there }));
    let cant_say = Err(ApiError::new(ErrorCode::Worker, "a worker that's gone"));
    let (seen_on, made_on, ours, another) = ("fix-the-login-bug", "alder", None, Some("0.9.0"));
    let last_seen = Branch { name: seen_on.into(), tip: "c1".into(), upstream: None };
    let last_seen = Branches { head: Head::Branch { name: seen_on.into() }, had: vec![last_seen] };
    let (watched, stopped, replaced) = (&[WATCH][..], &[STOP][..], &[WATCH, STOP][..]);
    let cases = [
        ("an archive that left the worktree", Move::Archive, there(true), ours, (Ready, made_on, false), watched),
        ("an archive that removed it", Move::Archive, there(false), ours, (Archived, seen_on, false), stopped),
        ("a restore that put it back", Move::Restore, there(true), ours, (Ready, made_on, true), watched),
        ("a restore that didn't", Move::Restore, there(false), ours, (Archived, made_on, false), stopped),
        ("an archive the worker can't say of", Move::Archive, cant_say, ours, (Ready, made_on, false), watched),
        ("an archive another build left", Move::Archive, there(true), another, (Ready, made_on, false), replaced),
    ];

    let (mut wrong, mut settled_by) = (Vec::new(), Vec::new());
    for (name, moving, said, build, settled, dealt_with) in cases {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_looking_often(dir.path());
        let id = WorkspaceId::from("w");
        let worktree = dir.path().join("ws/alder");
        std::fs::create_dir_all(&worktree).unwrap();
        hub.store.workspace_ready(&id, worktree.to_str().unwrap(), &made_on.into(), "main").unwrap();
        hub.branches_known(&id, last_seen.clone()).await;
        hub.store.start_move(&id, Move::Archive).unwrap();
        if moving == Move::Restore {
            hub.store.end_move(&id, Move::Archive, Ended::Done).unwrap();
            hub.store.start_move(&id, Move::Restore).unwrap();
        }
        let (link, asked) = worker_saying(said);
        serving(&hub, &build.map_or(link.clone(), |build| link.of_build(build)));

        hub.clone().settle_moves(vec![(id.clone(), moving)]).await;

        let workspace = hub.store.get_workspace(&id).unwrap();
        let set_up_again = workspace.setup != SetupStatus::NotStarted;
        let got = (workspace.status, workspace.branch.as_str(), set_up_again);
        if got != settled {
            wrong.push(format!("{name}: {got:?}, not {settled:?}"));
        }
        if hub.observations.keeps::<WorkspaceWorkerBuild>(&id) != build.is_some() {
            wrong.push(format!("{name}: which build its worker is wasn't said while it's kept to be replaced"));
        }
        if waiting::task::up_to(waiting::LIMIT, || *asked.lock() == dealt_with).await {
            settled_by.push((name, dir, hub, asked, dealt_with));
        } else {
            wrong.push(format!("{name}: its worker was asked {:?}, not {dealt_with:?}", asked.lock()));
        }
    }
    // Nothing says a worker won't be replaced, so advance tokio's clock past a few looks to catch any that would be.
    tokio::time::pause();
    tokio::time::advance(Timers::FOR_TESTS.look_every * 5).await;
    tokio::time::resume();
    for (name, _, _, asked, dealt_with) in &settled_by {
        if *asked.lock() != *dealt_with {
            wrong.push(format!("{name}: its worker was then asked {:?}, not only {dealt_with:?}", asked.lock()));
        }
    }
    assert!(wrong.is_empty(), "status, branch, whether it was set up again, and what its worker was asked: {wrong:#?}");
}

#[tokio::test]
async fn a_restore_put_back_forgets_what_was_said_of_the_worktree_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_looking_often(dir.path());
    let id = WorkspaceId::from("w");
    hub.store.workspace_ready(&id, "/ws/alder", &"alder".into(), "main").unwrap();
    hub.store.start_move(&id, Move::Archive).unwrap();
    hub.store.end_move(&id, Move::Archive, Ended::Done).unwrap();
    hub.store.start_move(&id, Move::Restore).unwrap();
    let branches = Branches { head: Head::Detached { commit: "c1".into() }, had: Vec::new() };
    hub.branches_known(&id, branches).await;
    let kept_while_restoring = hub.observations.keeps::<WorkspaceBranches>(&id);
    let (link, _) = worker_saying(Ok(WorkerResponse::WorktreeThere(WorktreeThereReply { there: false })));
    serving(&hub, &link);
    let mut feed = hub.subscribe_feed();

    hub.clone().settle_moves(vec![(id.clone(), Move::Restore)]).await;

    assert!(kept_while_restoring, "said while it was being restored");
    assert_eq!(hub.store.get_workspace(&id).unwrap().status, WorkspaceStatus::Archived, "put back");
    assert!(!hub.observations.keeps::<WorkspaceBranches>(&id), "forgotten as it was put back");
    let removed = std::iter::from_fn(|| feed.try_recv().ok()).any(|notice| {
        matches!(&*notice, HubNotice::ObservationRemoved { observation: ObservationKey::WorkspaceBranches { .. }, .. })
    });
    assert!(removed, "clients told");
}

const WATCH: &str = "watch the branches";
const STOP: &str = "stop";

fn worker_saying(said: Result<WorkerResponse, ApiError>) -> (Arc<WorkerLink>, Arc<Mutex<Vec<&'static str>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    let link = WorkerLink::answering(move |request| {
        if let WorkerRequest::WatchBranches(_) = request {
            kept.lock().push(WATCH);
        }
        if let WorkerRequest::Stop = request {
            kept.lock().push(STOP);
        }
        Some(if let WorkerRequest::WorktreeThere(_) = request {
            said.clone()
        } else if let WorkerRequest::SetupWorkspace(_) = request {
            Ok(WorkerResponse::SetupDone(SetupDone { code: Some(0) }))
        } else {
            Ok(WorkerResponse::Ok)
        })
    });
    (link, asked)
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
    let requests = asked.requests(worktree_asked_for);
    assert_eq!(requests.len(), 2);
    for (request, repo, branch) in [(&requests[0], "web", "cedar/start"), (&requests[1], "api", "birch/start")] {
        assert_eq!(request.repo_name, repo);
        assert_eq!(request.source, RepoSource::Checkout { path: format!("/{repo}") });
        assert_eq!(request.branch.as_str(), branch);
    }
}

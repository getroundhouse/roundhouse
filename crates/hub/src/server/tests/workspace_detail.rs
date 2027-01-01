use protocol::client::chat_lists::WorkspaceChange;
use protocol::client::comments::CommentAdd;
use protocol::client::workspaces::{DetailChange, RunningSetup, SkipSetupRefusal, WorkspaceDetail, WorkspacesClient};
use protocol::fixtures::observed::{branches, current, worker_build};
use protocol::model::{
    Branches, ChangeSummary, CommentDraft, DiffSide, Head, Observation, ObservationKey, Observed, OwnPullRequestDetail,
    OwnPullRequestSaid, PullRequestLinked, Rev, SetupStatus, WorkspaceId,
};
use protocol::terminal::TerminalExit;
use rrpc::{Apply, Error, Update, Watch};
use waiting::task::{for_signal, wait};

use super::{Pause, application_session, revocable_service};
use crate::hub::tests::{hub_in, terminal_in_w};
use crate::hub::{Followed, TerminalWorker};
use crate::lifecycle::Input;

fn draft() -> CommentDraft {
    CommentDraft { path: "file".into(), side: DiffSide::New, line: 1, range: None, editing: None, text: "why?".into() }
}

#[tokio::test]
async fn only_watching_detail_keeps_the_workspace_current_and_revocation_releases_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let id = WorkspaceId::from("w");
    // Watching detail reads the pull request. Finding none again saves nothing, so only the observations change detail.
    hub.store().set_workspace_pull_request(&id, Some(&PullRequestLinked { link: None }), None).unwrap();
    let follows = || hub.followed(&Followed::Workspace(id.clone()));
    let mut list = api.list().watch().await.unwrap();
    let mut terminals = api.terminals(id.clone()).watch().await.unwrap();
    let baseline = api.detail(id.clone()).snapshot().await.unwrap();
    assert_eq!(baseline.can_compare, Some(true));
    assert!(hub.running_worker(&id).is_none());
    assert!(!follows());
    let detail = api.detail(id.clone()).watch().await.unwrap();
    assert_eq!(detail.initial, baseline);
    assert!(follows());
    drop(detail);
    wait("release after dropping detail while the terminal list stays open", || !follows()).await;
    let mut detail = api.detail(id.clone()).watch().await.unwrap();
    let (workspace_id, rev) = (|| id.clone(), Rev::default());
    let pull_request = current(OwnPullRequestSaid { pull_request: None });
    for (through, observation) in (1..).zip([
        Observation::WorkspaceChanges {
            workspace_id: workspace_id(),
            changes: current(ChangeSummary::new("base".into(), Vec::new())),
            rev,
        },
        branches("w", Branches { head: Head::Detached { commit: "base".into() }, had: Vec::new() }),
        Observation::WorkspacePullRequest { workspace_id: workspace_id(), pull_request, rev },
        Observation::WorkspacePullRequestDetail {
            workspace_id: workspace_id(),
            detail: current(OwnPullRequestDetail { pull_request: None }),
            rev,
        },
        Observation::WorkspaceRepositoryUnseen { workspace_id: workspace_id(), unseen: current(None), rev },
        worker_build("w", Some("another")),
    ]) {
        hub.seed_observation(observation).await.unwrap();
        let Update::Value(change) = for_signal("the observation", detail.next()).await.unwrap() else { panic!() };
        detail.initial.apply(change, through).unwrap();
        assert_eq!(detail.initial, api.detail(id.clone()).snapshot().await.unwrap());
    }
    hub.seed_observation_removed(ObservationKey::WorkspaceWorkerBuild { workspace_id: workspace_id() }).await.unwrap();
    assert!(matches!(
        for_signal("forgotten build", detail.next()).await,
        Ok(Update::Value(DetailChange::Build(Observed::NotKnown)))
    ));
    assert!(!hub.has_scheduler(&"s".into()));
    assert!(!hub.has_workspace_lifecycle(&id));
    revoke.send_replace(true);
    assert!(matches!(for_signal("detail revoked", detail.next()).await, Err(Error::Unauthorized)));
    assert!(matches!(for_signal("terminals revoked", terminals.next()).await, Err(Error::Unauthorized)));
    assert!(matches!(for_signal("directory revoked", list.next()).await, Err(Error::Unauthorized)));
    wait("the last workspace watch to leave", || !follows()).await;
}

async fn setup_becomes(detail: &mut Watch<WorkspaceDetail, DetailChange>, expected: Option<RunningSetup>) {
    while detail.initial.running_setup != expected {
        let Update::Value(change) = for_signal("setup to change", detail.next()).await.unwrap() else { panic!() };
        detail.initial.apply(change, detail.through()).unwrap();
    }
}

#[tokio::test]
async fn detail_shows_a_saved_attempt_and_its_skip_before_the_script_ends() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = WorkspaceId::from("w");
    let started = hub.store().advance_workspace(&id, Input::StartSetup, None).unwrap().unwrap();
    let attempt = started.view.setup_attempt().unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let mut detail = api.detail(id.clone()).watch().await.unwrap();
    assert_eq!(detail.initial.running_setup, Some(RunningSetup { attempt, skipping: false }));
    assert_eq!(api.detail(id.clone()).snapshot().await.unwrap(), detail.initial);
    assert!(!hub.has_workspace_lifecycle(&id));
    let before = hub.workspace(&id).await.unwrap();

    assert_eq!(api.skip_setup(id.clone(), attempt).await.unwrap(), Ok(()));
    setup_becomes(&mut detail, Some(RunningSetup { attempt, skipping: true })).await;
    assert_eq!(api.detail(id.clone()).snapshot().await.unwrap(), detail.initial);
    assert_eq!(hub.workspace(&id).await.unwrap(), before);
    assert_eq!(before.setup, SetupStatus::Running);
    assert_eq!(hub.status().running_setups, 1);

    let owner = hub.workspace_lifecycle(&id).await.unwrap();
    let ended = owner.apply(Input::SetupEnded(attempt, Some(0))).await.unwrap().unwrap();
    assert_eq!(ended.view.setup, SetupStatus::Failed { code: None });
    setup_becomes(&mut detail, None).await;
    assert_eq!(hub.status().running_setups, 0);

    let next = owner.apply(Input::StartSetup).await.unwrap().unwrap().view.setup_attempt().unwrap();
    assert_ne!(next, attempt);
    assert_eq!(api.skip_setup(id.clone(), attempt).await.unwrap(), Ok(()));
    let running = Some(RunningSetup { attempt: next, skipping: false });
    setup_becomes(&mut detail, running).await;
    assert_eq!(api.detail(id.clone()).snapshot().await.unwrap(), detail.initial);
    drop(detail);
    wait("detail to close during setup", || !hub.followed(&Followed::Workspace(id.clone()))).await;
    assert_eq!(hub.status().running_setups, 1);
    assert_eq!(api.detail(id).snapshot().await.unwrap().running_setup, running);
    assert_eq!(api.skip_setup("gone".into(), attempt).await.unwrap(), Err(SkipSetupRefusal::NoWorkspace));
}

#[tokio::test]
async fn a_draft_saved_during_delivery_reaches_only_its_pane_and_the_directory_revision() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service.clone(), None);
    let api = WorkspacesClient::new(connection.client());
    let id = WorkspaceId::from("w");
    let mut list = api.list().watch().await.unwrap();
    let pause = std::sync::Arc::new(Pause::default());
    let slow = application_session(service, Some(pause.clone()));
    let first = CommentDraft { text: "long enough to pause after the first hundred bytes".repeat(4), ..draft() };
    hub.workspace_comment_draft(id.clone(), Some(first.clone())).await.unwrap();
    let opening = tokio::spawn(WorkspacesClient::new(slow.client()).detail(id.clone()).watch());
    for_signal("the detail to start", pause.started.notified()).await;
    let saved = hub.workspace_comment_draft(id.clone(), Some(draft())).await.unwrap();
    pause.resume.notify_one();
    let mut watch = opening.await.unwrap().unwrap();
    assert_eq!(watch.initial.comment_draft, Some(first));
    let Update::Value(edit) = for_signal("the newer draft", watch.next()).await.unwrap() else { panic!() };
    watch.initial.apply(edit, 1).unwrap();
    assert_eq!(watch.initial.comment_draft, Some(draft()));
    while list.initial.get(&id).unwrap().rev < saved.rev {
        let Update::Value(update) = for_signal("the revision", list.next()).await.unwrap() else { panic!() };
        assert!(matches!(&update,WorkspaceChange::Revision{id:changed,..} if changed==&id));
        list.initial.apply(update, 1).unwrap();
    }
    let added = hub
        .comment_add(CommentAdd {
            workspace_id: id.clone(),
            path: draft().path,
            side: DiffSide::New,
            line: 1,
            range: None,
            text: draft().text,
            client_request_id: None,
        })
        .await
        .unwrap();
    for through in [2, 3] {
        let Update::Value(change) = for_signal("the comment and cleared draft", watch.next()).await.unwrap() else {
            panic!()
        };
        watch.initial.apply(change, through).unwrap();
    }
    assert_eq!(watch.initial.comments, std::slice::from_ref(&added));
    assert_eq!(watch.initial.comment_draft, None);
    hub.comment_delete(added.id).await.unwrap();
    let Update::Value(change) = for_signal("the deletion", watch.next()).await.unwrap() else { panic!() };
    watch.initial.apply(change, 4).unwrap();
    assert_eq!(watch.initial, api.detail(id.clone()).snapshot().await.unwrap());
    assert!(watch.initial.comments.is_empty());

    assert!(!hub.has_scheduler(&"s".into()));
}

#[tokio::test]
async fn an_open_terminal_list_follows_a_shell_and_agrees_with_a_list_opened_later() {
    let dir = tempfile::tempdir().unwrap();
    let TerminalWorker { hub, worker } = TerminalWorker::running(dir.path()).await;
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let id = WorkspaceId::from("w");
    let mut watch = api.terminals(id.clone()).watch().await.unwrap();
    assert!(watch.initial.terminals.is_empty());

    let opened = hub.terminal_open(terminal_in_w("t")).await.unwrap();
    let Update::Value(shown) = for_signal("the terminal", watch.next()).await.unwrap() else { panic!() };
    assert_eq!(shown.terminals, [opened]);
    let mut later = api.terminals(id.clone()).watch().await.unwrap();
    assert_eq!(later.initial, shown);

    worker.end_terminal(&"t".into(), TerminalExit { code: Some(0) });
    for watch in [&mut watch, &mut later] {
        let Update::Value(ended) = for_signal("the shell to end", watch.next()).await.unwrap() else { panic!() };
        assert_eq!(ended, api.terminals(id.clone()).snapshot().await.unwrap());
        assert!(ended.terminals.is_empty());
    }
}

#[tokio::test]
async fn deletion_expires_both_open_reads_and_later_opens() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let id = WorkspaceId::from("other");
    crate::store::tests::another_workspace(hub.store(), id.as_str());
    let mut detail = api.detail(id.clone()).watch().await.unwrap();
    let mut terminals = api.terminals(id.clone()).watch().await.unwrap();
    hub.store().discard_workspace(&id, "failed to start").unwrap().0.unwrap();
    assert!(matches!(for_signal("deleted workspace", detail.next()).await, Err(Error::Expired)));
    assert!(matches!(for_signal("deleted workspace terminals", terminals.next()).await, Err(Error::Expired)));
    assert_eq!(api.detail(id.clone()).snapshot().await, Err(Error::Expired));
    assert_eq!(api.terminals(id).snapshot().await, Err(Error::Expired));
}

#[tokio::test]
async fn changing_a_pull_requests_body_only_updates_its_open_pane() {
    use protocol::model::{Local, OwnSummary, PullRequestSaid};

    use crate::hub::WorkspacePullRequest;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = WorkspaceId::from("w");
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let mut pr = PullRequestSaid::of(&protocol::fixtures::pull_request(7));
    let summary =
        |pr| OwnPullRequestSaid { pull_request: Some(OwnSummary { pull_request: pr, local: Local::default() }) };
    hub.observation_read::<WorkspacePullRequest>(id.clone(), summary(pr.clone()), 1).await.result().unwrap();
    let mut list = api.list().watch().await.unwrap();
    let mut detail = api.detail(id.clone()).watch().await.unwrap();
    assert_eq!(list.initial.get(&id).unwrap().pull_request.unwrap().number, pr.number);
    pr.summary.about.body = "a".repeat(400);
    hub.observation_read::<WorkspacePullRequest>(id.clone(), summary(pr), 2).await.result().unwrap();
    let Update::Value(change) = for_signal("a new body", detail.next()).await.unwrap() else { panic!() };
    detail.initial.apply(change, 1).unwrap();
    assert_eq!(detail.initial.summary, hub.observation::<WorkspacePullRequest>(&id));
    assert_eq!(list.initial, api.list().snapshot().await.unwrap());
    hub.observation_gone::<WorkspacePullRequest>(id).await.result().unwrap();
    let Update::Value(WorkspaceChange::Put(row)) = for_signal("the first visible change", list.next()).await.unwrap()
    else {
        panic!()
    };
    assert!(row.pull_request.is_none());
}

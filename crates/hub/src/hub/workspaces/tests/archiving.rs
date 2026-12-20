use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::fixtures;
use protocol::model::{ChildWorktree, SetupStatus, WorkspaceStatus};
use protocol::prompt::Prompt;
use protocol::worker::{GitStatus, WorkerRequest};

use crate::browser_sessions::tests::stand_in::{stopped, with_a_stand_in};
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, a_turn, answering_first, hub_with_stand_in_workers};
use crate::hub::workspace_lines;

const OTHER: &str = "/ws/.children/try";

/// Refused before anything changes, for the workspace's own worktree and for another made for it, which the refusal
/// names.
#[tokio::test]
async fn a_worktree_whose_status_cant_be_read_is_archived_only_when_forced() {
    for (case, its_worktree) in [("its own worktree", true), ("another of its worktrees", false)] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
        a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await;
        workspace_lines::tests::read(&hub, &workspace.id).await;
        // Once the settling of the workspace's other worktrees, which taking on its worker starts on a separate task,
        // has finished, so it doesn't find the one added next and ask after it while the archive is counted. It takes
        // this gate first, which it has by now, since the test's single thread has run it at an await since.
        drop(hub.child_gate(&workspace.id).write_owned().await);
        let other = ChildWorktree {
            workspace_id: workspace.id.clone(),
            session_id: chat.id.clone(),
            path: OTHER.into(),
            ..fixtures::child_worktree("try")
        };
        hub.store.insert_child(&other, &"k".into()).unwrap();
        hub.store.child_ready(&other.id).unwrap();
        let unreadable = if its_worktree { workspace.path.clone().unwrap() } else { OTHER.to_string() };
        answering_first(&hub, &workspace.id, &asked, move |request| {
            let WorkerRequest::GitStatus(GitStatus { path, .. }) = request else { return None };
            (*path == unreadable).then(|| Err(ApiError::new(ErrorCode::Worker, "not a git repository")))
        });
        // The launch can still be asking for the agent's account after the turn ends.
        let account = |request: &WorkerRequest| matches!(request, WorkerRequest::AccountFor(_)).then_some(());
        waiting::task::until(TIMEOUT, "the launch's account request", || !asked.requests(account).is_empty()).await;
        let before = asked.requests(|_| Some(())).len();

        let refused = hub.workspace_archive(workspace.id.clone(), false).await;

        let refused = refused.expect_err(&format!("{case}: archived unforced, though a status couldn't be read"));
        assert_eq!(refused.code, ErrorCode::NeedsForce, "{case}: so whoever asked is offered to force: {refused:?}");
        let said = &refused.message;
        assert!(said.contains("not a git repository"), "{case}: it says what couldn't be read: {said}");
        let names_other = said.starts_with(&format!("In {OTHER}: "));
        assert_eq!(
            names_other, !its_worktree,
            "{case}: it names the worktree only when it isn't the workspace's: {said}"
        );
        let archiving: Vec<_> = asked.requests(|request| Some(request.clone())).split_off(before);
        let read = |request: &&WorkerRequest| matches!(request, WorkerRequest::GitStatus(_));
        assert_eq!(archiving.iter().filter(read).count(), 2, "{case}: both statuses were read: {archiving:?}");
        let changing: Vec<_> = archiving.iter().filter(|request| !read(request)).collect();
        assert!(changing.is_empty(), "{case}: refusing asked its worker for more than statuses: {changing:?}");
        assert!(hub.live_session(&chat.id).await.unwrap().agent_running(), "{case}: the chat's agent was stopped");
        assert_eq!(hub.store.get_workspace(&workspace.id).unwrap().status, WorkspaceStatus::Ready, "{case}");

        let forced = hub.workspace_archive(workspace.id.clone(), true).await.unwrap();

        assert_eq!(forced.status, WorkspaceStatus::Archived, "{case}");
    }
}

/// The browser stops once no session is open, as it does once they're unused.
#[tokio::test]
async fn archiving_a_workspace_closes_its_browser_session_and_the_browser_with_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let record = with_a_stand_in(dir.path());
    hub.browser.turn(true);
    let (workspace, chat) = a_chat(&hub).await;
    let tab = hub.browser.chat_tab(&workspace.id, &chat.id).await.unwrap();
    hub.browser.chat_tab(&"elsewhere".into(), &"a".into()).await.unwrap();
    let browser = record.browsers()[0];

    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();
    let (closed, running) = (record.closed(), process::testing::is_running(browser));
    hub.browser.close(&"elsewhere".into()).await;

    assert_eq!(closed, [tab.tab.context().clone()]);
    assert!(running, "it stopped with a session open");
    assert!(hub.browser.tabs(&workspace.id).is_empty());
    stopped(browser).await;
}

/// Each is told as it starts, so every client shows the workspace on its way out or back, and again once it's done.
#[tokio::test]
async fn archiving_and_restoring_are_each_announced_as_they_start_and_once_theyre_done() {
    use WorkspaceStatus::{Archived, Archiving, Ready, Restoring};
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let mut feed = hub.subscribe_feed();
    let (workspace, _) = a_chat(&hub).await;
    let set_up = |notice: &HubNotice| {
        let HubNotice::Workspace(it) = notice else { return false };
        it.id == workspace.id && it.setup == SetupStatus::Succeeded
    };
    while !set_up(&tokio::time::timeout(TIMEOUT, feed.recv()).await.expect("its setup to finish").unwrap()) {}

    let archived = hub.workspace_archive(workspace.id.clone(), true).await.unwrap();
    // Archiving closed its worker, and a stand-in has no command to start another by, so one takes its place.
    answering_first(&hub, &workspace.id, &asked, |_| None);
    let restored = hub.workspace_restore(workspace.id.clone()).await.unwrap();

    let mut told: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok().map(Arc::unwrap_or_clone))
        .filter_map(|notice| {
            let HubNotice::Workspace(it) = notice else { return None };
            (it.id == workspace.id).then_some(it)
        })
        .collect();
    assert!(told.contains(&archived), "the archive as it was answered: {told:?}");
    told.dedup_by_key(|it| it.status);
    // Any copy told as it was ready before the archive started is left out.
    let shown: Vec<_> = told.iter().map(|it| it.status).skip_while(|status| *status == Ready).collect();
    assert_eq!(shown, [Archiving, Archived, Restoring, Ready]);
    assert_eq!(restored.status, Ready);
}

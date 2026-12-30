use protocol::client::chat_lists::WorkspaceChange;
use protocol::client::chats::ChatsClient;
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::workspaces::WorkspacesClient;
use protocol::model::DraftToKeep;
use rrpc::{Apply, Error, Update};
use waiting::task::for_signal;

use super::{application_session, revocable_service};
use crate::hub::tests::hub_in;
use crate::store::Creation;
use crate::store::tests::{another_workspace, new_chat};

#[tokio::test]
async fn the_index_and_picker_are_independent_and_neither_admits_work() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let store = hub.store();
    another_workspace(store, "other");
    let id = "s".into();
    let workspace = protocol::model::WorkspaceId::from("w");
    let mut list = api.list().watch().await.unwrap();
    let mut other = api.list().watch().await.unwrap();
    assert_eq!(list.initial, other.initial);
    assert_eq!(list.initial.workspaces.len(), 2);
    let mut picker = ChatsClient::new(connection.client()).list(workspace.clone()).watch().await.unwrap();
    assert_eq!(picker.initial.chats.len(), 1);
    assert!(!hub.has_scheduler(&id));
    let mut local = list.initial.clone();
    store.set_draft(&id, &DraftToKeep::new("private text"), None).unwrap();
    for watch in [&mut list, &mut other] {
        let Update::Value(WorkspaceChange::Activity { id, activity }) =
            for_signal("the draft indicator", watch.next()).await.unwrap()
        else {
            panic!("expected a workspace update");
        };
        assert_eq!(id, workspace);
        assert!(activity.drafted);
        local.apply(WorkspaceChange::Activity { id, activity }, 1).unwrap();
    }
    let Update::Value(chats) = for_signal("the picker", picker.next()).await.unwrap() else { panic!() };
    assert!(chats.chats[0].drafted);
    assert!(!hub.has_scheduler(&id));
    store.set_draft(&id, &DraftToKeep::new("more text"), None).unwrap();
    store.create_chat(&new_chat("second", "w"), Creation::Seed).unwrap();
    let Update::Value(chats) = for_signal("the new chat", picker.next()).await.unwrap() else { panic!() };
    assert_eq!(chats.chats.len(), 2);
    assert!(!hub.has_scheduler(&"second".into()));
    assert_eq!(ChatsClient::new(connection.client()).list("other".into()).snapshot().await.unwrap().chats.len(), 0);
    assert!(local.get(&workspace).unwrap().activity.drafted);
    revoke.send_replace(true);
    assert!(matches!(for_signal("the picker to lose access", picker.next()).await, Err(Error::Unauthorized)));
}

#[tokio::test]
async fn opening_during_a_draft_change_preserves_the_change_and_a_deleted_chat_disappears() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    // The test transport pauses after the first hundred bytes.
    for name in ["alder", "beech", "cedar", "elm"] {
        another_workspace(hub.store(), name);
    }
    let pause = std::sync::Arc::new(super::Pause::default());
    let connection = application_session(service, Some(pause.clone()));
    let api = WorkspacesClient::new(connection.client());
    let opening = tokio::spawn(api.list().watch());
    for_signal("the snapshot to start delivery", pause.started.notified()).await;
    let id = "s".into();
    hub.store().set_draft(&id, &DraftToKeep::new("first"), None).unwrap();
    pause.resume.notify_one();
    let mut index = opening.await.unwrap().unwrap();
    assert!(!index.initial.get(&"w".into()).unwrap().activity.drafted);
    for expected in [true, false] {
        if !expected {
            hub.close_chat(id.clone()).await.unwrap();
        }
        let Update::Value(WorkspaceChange::Activity { activity, .. }) =
            for_signal("the changed row", index.next()).await.unwrap()
        else {
            panic!("expected a workspace update");
        };
        assert_eq!(activity.drafted, expected);
    }
    assert!(!hub.has_scheduler(&id));
}

#[tokio::test]
async fn the_directory_tracks_dated_current_and_forgotten_readings_without_a_workspace_watch() {
    use protocol::model::{LineCounts, Local, Observed, OwnPullRequestSaid, OwnSummary, PullRequestSaid, WorkspaceId};

    use crate::hub::{WorkspaceLines, WorkspacePullRequest};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id = WorkspaceId::from("w");
    hub.store().workspace_ready(&id, "/w", &"alder".into(), "main").unwrap();
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = WorkspacesClient::new(connection.client());
    let lines = LineCounts { added: 3, removed: 7 };
    hub.observation_read::<WorkspaceLines>(id.clone(), lines, 42).await.result().unwrap();
    let mut list = api.list().watch().await.unwrap();
    let before = list.initial.get(&id).unwrap().clone();
    assert_eq!(before.lines, Observed::AsOf { value: lines, as_of_ms: 42 });
    assert!(before.pull_request.is_none());

    let value = OwnPullRequestSaid {
        pull_request: Some(OwnSummary {
            pull_request: PullRequestSaid::of(&protocol::fixtures::pull_request(7)),
            local: Local { ahead: 1, ..Local::default() },
        }),
    };
    hub.observations_kept_current::<WorkspacePullRequest>().await;
    hub.observation_read::<WorkspacePullRequest>(id.clone(), value.clone(), 43).await.result().unwrap();
    let Update::Value(WorkspaceChange::Put(row)) = for_signal("the pull request", list.next()).await.unwrap() else {
        panic!()
    };
    let pr = value.pull_request.unwrap().pull_request;
    assert_eq!(row.pull_request.unwrap().number, pr.number);
    assert_eq!(row.pull_request.unwrap().phase, pr.summary.phase());
    assert_eq!(row.lines, before.lines);
    assert_eq!(row.rev, before.rev);

    hub.worktree_observations_gone(&id).await;
    let Update::Value(WorkspaceChange::Put(cleared)) = for_signal("forgotten lines", list.next()).await.unwrap() else {
        panic!()
    };
    assert_eq!(cleared.lines, Observed::NotKnown);
    assert_eq!(cleared.pull_request, row.pull_request);
    assert_eq!(api.list().snapshot().await.unwrap().get(&id), Some(cleared.as_ref()));
    assert!(!hub.has_scheduler(&"s".into()));
}

#[tokio::test]
async fn a_chat_started_in_another_workspace_follows_the_call_until_the_target_is_deleted() {
    use protocol::client::related_records::{Start, Target, Update as RecordsUpdate};
    use protocol::model::StartedBy;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = TranscriptsClient::new(connection.client());
    let store = hub.store();
    another_workspace(store, "other");
    let caller = protocol::model::ChatId::from("s");
    let mut watch = api.related(caller.clone()).watch().await.unwrap();
    let mut chat = new_chat("other-chat", "other");
    chat.by = StartedBy::Chat { chat_id: caller.clone(), call: Some("call".into()) };
    store.create_chat(&chat, Creation::Seed).unwrap();
    let Update::Value(RecordsUpdate::Replace(now)) =
        for_signal("the other chat to appear", watch.next()).await.unwrap()
    else {
        panic!()
    };
    assert_eq!(now.starts, [Start { call: "call".into(), target: Target::Chat(chat.id.clone()) }]);
    store.delete_unused_chat(&chat.id).unwrap().unwrap();
    let Update::Value(RecordsUpdate::Replace(now)) =
        for_signal("the other chat to disappear", watch.next()).await.unwrap()
    else {
        panic!()
    };
    assert!(now.starts.is_empty());
    assert!(!hub.has_scheduler(&caller));
    assert!(!hub.has_scheduler(&chat.id));
}

#[tokio::test]
async fn approval_watch_sees_a_fresh_wait_even_if_the_client_missed_the_whole_turn() {
    use protocol::worker::executions::{Foreground, WorkerEvent};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = ChatsClient::new(connection.client());
    let store = hub.store();
    let mut watch = api.notification_candidates().watch().await.unwrap();
    assert!(watch.initial.chats.is_empty());
    let report = |foreground| {
        let mut execution = hub_scheduling::testing::running();
        execution.foreground = foreground;
        store.hears("s", WorkerEvent::ExecutionChanged(Box::new(execution)));
    };
    report(Foreground::WaitingApproval { turn: 1 });
    let first = for_signal("waiting for approval", watch.next()).await.unwrap();
    let Update::Value(first) = first else { panic!() };
    assert!(first.put[&protocol::model::ChatId::from("s")].waiting_since.unwrap() > watch.initial.through);
    let mut applied = watch.initial.clone();
    applied.apply(first, 1).unwrap();
    report(Foreground::WaitingApproval { turn: 1 });
    store.set_draft(&"s".into(), &DraftToKeep::new("still waiting"), None).unwrap();
    assert_eq!(api.notification_candidates().snapshot().await.unwrap().chats, applied.chats);
    let mut waiting = api.notification_candidates().watch().await.unwrap();
    report(Foreground::Running { turn: 1 });
    let Update::Value(resumed) = for_signal("approval resolved", waiting.next()).await.unwrap() else { panic!() };
    waiting.initial.apply(resumed, 1).unwrap();
    assert!(waiting.initial.chats.is_empty());
    report(Foreground::WaitingApproval { turn: 2 });
    let after = api.notification_candidates().snapshot().await.unwrap();
    assert!(after.chats[&protocol::model::ChatId::from("s")].waiting_since.unwrap() > applied.through);
    assert!(!hub.has_scheduler(&"s".into()));
    let mut current = api.notification_candidates().watch().await.unwrap();
    store.change_closed(&mut crate::store::Schedule::new("s".into()), true, false).unwrap();
    let Update::Value(closed) = for_signal("close", current.next()).await.unwrap() else { panic!() };
    assert_eq!(closed.remove, [protocol::model::ChatId::from("s")]);
    current.initial.apply(closed, 1).unwrap();
    assert!(current.initial.chats.is_empty());
    revoke.send_replace(true);
    assert!(matches!(for_signal("revocation", current.next()).await, Err(Error::Unauthorized)));
}

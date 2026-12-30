use std::sync::Arc;

use protocol::client::chat_controls::{ChatControlsClient, RestartRefusal};
use protocol::client::chats::{ChatMeta, ChatsClient};
use protocol::client::prompts::{PromptRefusal, PromptsClient, Saved, Timing};
use protocol::client::window::{PromptState, SentPrompt};
use protocol::model::{DraftToKeep, Seq};
use protocol::prompt::{ComposerSelection, Prompt, SelectionOrigin};
use protocol::worker::executions::WorkerEvent;
use rrpc::{Error, Update};
use test_worker::ScriptedExecutions;
use waiting::task::for_signal;

use super::{Pause, application_session, revocable_service, the_chat};
use crate::hub::tests::{hub_in, transcript, until_chat, until_sent};
use crate::store::{Fact, View};

#[tokio::test]
async fn a_chats_view_follows_what_its_sent_until_the_client_is_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = ChatControlsClient::new(connection.client());
    assert_eq!(api.state("nowhere".into()).snapshot().await, Err(Error::Expired));
    let mut watch = api.state("s".into()).watch().await.unwrap();
    let mut second = api.state("s".into()).watch().await.unwrap();
    assert_eq!(watch.initial, second.initial);
    assert!(!watch.initial.delivery.has_pending);
    let mut first_log = transcript(connection.client(), &watch.initial.id).await;
    let mut second_log = transcript(connection.client(), &watch.initial.id).await;
    assert!(!hub.has_scheduler(&watch.initial.id));

    let prompt = Prompt::new("Fix it").with_selection(watch.initial.composer_selection());
    let saved =
        PromptsClient::new(connection.client()).submit("s".into(), "a".into(), prompt, Timing::Now).await.unwrap();
    assert_eq!(saved, Ok(Saved::Sent { logged: Seq::FIRST }));
    for (reader, log) in [(&mut watch, &mut first_log), (&mut second, &mut second_log)] {
        until_chat(reader, |chat| chat.delivery.has_pending).await;
        let sent = SentPrompt { id: "a".into(), logged: Seq::FIRST, state: PromptState::Pending };
        assert_eq!(until_sent(log, |sent| !sent.is_empty()).await, [sent]);
    }
    drop((second, second_log));
    let refused = PromptsClient::new(connection.client()).send_now("s".into(), "never queued".into()).await.unwrap();
    assert_eq!(refused, Err(PromptRefusal::Missing));

    let chats = ChatsClient::new(connection.client());
    assert_eq!(chats.meta("nowhere".into()).snapshot().await, Err(Error::Expired));
    let mut meta = chats.meta("s".into()).watch().await.unwrap();
    hub.close_chat("s".into(), true).await.unwrap();
    let closed = until_chat(&mut meta, |chat| !chat.is_open()).await;
    assert_eq!(chats.meta(closed.id.clone()).snapshot().await.unwrap(), closed);
    waiting::task::wait("the scheduler to leave while the reader stays", || !hub.has_scheduler(&closed.id)).await;
    hub.reopen_chat("s".into()).await.unwrap();
    until_chat(&mut meta, ChatMeta::is_open).await;

    revoke.send_replace(true);
    let ended = for_signal("the client to lose access", async {
        loop {
            if let Err(e) = watch.next().await {
                break e;
            }
        }
    })
    .await;
    assert_eq!(ended, Error::Unauthorized);
    assert_eq!(api.stop("s".into()).await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn a_running_turn_needs_force_to_restart_and_a_disconnect_changes_its_view() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let edits = ChatControlsClient::new(connection.client());
    let mut watch = edits.state("s".into()).watch().await.unwrap();

    let chat = the_chat(&hub).await;
    let worker = ScriptedExecutions::default();
    worker.publish(&watch.initial.id, WorkerEvent::ExecutionChanged(Box::new(hub_scheduling::testing::running())));
    let link = worker.connect();
    let lost = chat.connect(link.client()).await.unwrap();
    let active = until_chat(&mut watch, |chat| chat.in_turn() && !chat.activity.stale).await;
    let restart = edits.restart(active.id.clone(), active.activity.turn.unwrap().run, false).await.unwrap();
    assert_eq!(restart, Err(RestartRefusal::Interrupts { turn: true, background: 0 }));

    drop(link);
    for_signal("the chat to lose its worker", lost).await.unwrap();
    let disconnected = until_chat(&mut watch, |chat| chat.activity.stale).await;

    assert_eq!(disconnected.activity.turn, active.activity.turn);
    assert_eq!(disconnected.rev, active.rev);

    let link = worker.connect();
    let _lost = chat.connect(link.client()).await.unwrap();
    let current = until_chat(&mut watch, |chat| !chat.activity.stale).await;
    assert_eq!(current, active);
    assert_eq!(edits.state(active.id.clone()).snapshot().await.unwrap(), current);
}

#[tokio::test]
async fn a_draft_saved_during_delivery_reaches_the_reader_and_deletion_expires_it_without_a_scheduler() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, _revoke) = revocable_service(hub.clone(), &client);
    let pause = Arc::new(Pause::default());
    let paused = application_session(service.clone(), Some(pause.clone()));
    let connection = application_session(service, None);
    let api = ChatControlsClient::new(connection.client());
    let id = protocol::model::ChatId::from("s");
    let drafts = protocol::client::chat_drafts::ChatDraftsClient::new(connection.client());
    let store = hub.store();
    let seed = "a".repeat(200);
    store.set_draft(&id, &DraftToKeep::new(&seed), None).unwrap();
    let opening = tokio::spawn(
        protocol::client::chat_drafts::ChatDraftsClient::new(paused.client()).composer(id.clone()).watch(),
    );
    for_signal("the opening snapshot to start delivery", pause.started.notified()).await;
    let chat_signal = store.watch(View::Controls(id.clone()));
    let list_signal = store.watch(View::Chats("w".into()));
    let (saved, _) = store.set_draft(&id, &DraftToKeep::new("first"), None).unwrap();
    assert!(!chat_signal.has_changed().unwrap());
    assert!(!list_signal.has_changed().unwrap());
    pause.resume.notify_one();
    let mut editor = opening.await.unwrap().unwrap();
    assert_eq!(editor.initial.draft.text, seed);
    let Update::Value(kept) = for_signal("the first edit", editor.next()).await.unwrap() else { panic!() };
    assert_eq!(kept, saved);
    assert!(kept.rev > editor.initial.rev);
    let mut watch = api.state(id.clone()).watch().await.unwrap();
    let mut decision = drafts.decision(id.clone(), "ask".into()).watch().await.unwrap();
    assert!(decision.initial.draft.is_none());
    assert!(!decision.initial.open);
    let choice =
        ComposerSelection { selection: hub_scheduling::testing::another_agent(), origin: SelectionOrigin::Manual };
    store.write_composer(&id, &choice, None).unwrap();
    let picked = until_chat(&mut watch, |chat| chat.composer == choice).await;
    assert_eq!(picked.agent.selection, watch.initial.agent.selection);
    assert!(!hub.has_scheduler(&id));
    hub.close_chat(id.clone(), false).await.unwrap();
    assert!(matches!(for_signal("controls expired", watch.next()).await, Err(Error::Expired)));
    assert!(matches!(for_signal("draft expired", editor.next()).await, Err(Error::Expired)));
    let expired = for_signal("decision expired", async {
        loop {
            if let Err(error) = decision.next().await {
                break error;
            }
        }
    })
    .await;
    assert_eq!(expired, Error::Expired);
    assert!(!hub.has_scheduler(&id));
}

#[tokio::test]
async fn the_answer_editor_sees_only_its_approval_and_loses_the_draft_on_resolution() {
    use protocol::client::chat_drafts::ChatDraftsClient;
    use protocol::fixtures::{approval_request, to_run};
    use protocol::model::{ChatId, DecisionDraft, SoFar};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub.clone(), &client);
    let connection = application_session(service, None);
    let api = ChatDraftsClient::new(connection.client());
    let id = ChatId::from("s");
    let store = hub.store();
    let mut watch = api.decision(id.clone(), "first".into()).watch().await.unwrap();
    assert!(watch.initial.draft.is_none());
    assert!(!watch.initial.open);
    for name in ["other", "first"] {
        store.append(&id, None, &approval_request(name, to_run("ls")).into()).unwrap();
    }
    let opened = until_chat(&mut watch, |request| request.open).await;
    assert_eq!(opened.approval.as_str(), "first");
    assert!(opened.draft.is_none());
    let changed = store.watch(View::Decision(id.clone()));
    store.chat_changed(&id, &"w".into(), &[Fact::Work]);
    assert!(!changed.has_changed().unwrap());
    let draft = |name: &str| DecisionDraft {
        approval_id: name.into(),
        so_far: SoFar::Use { chosen: None, words: "once".into(), writing: true },
    };
    for name in ["other", "first"] {
        let saved = api.save_decision(id.clone(), name.into(), name.into(), Some(draft(name))).await.unwrap().unwrap();
        assert!(saved.open);
        assert_eq!(saved.draft, Some(draft(name)));
        if name == "first" {
            let Update::Value(kept) = for_signal("the matching answer", watch.next()).await.unwrap() else { panic!() };
            assert_eq!(kept, saved);
        }
    }
    store.append(&id, None, &crate::store::cancelled_approval("first".into())).unwrap();
    let Update::Value(empty) = for_signal("the resolution", watch.next()).await.unwrap() else { panic!() };
    assert_eq!(empty.approval.as_str(), "first");
    assert!(!empty.open);
    assert!(empty.draft.is_none());
    let mut other = api.decision(id.clone(), "other".into()).watch().await.unwrap();
    assert!(other.initial.open);
    assert!(other.initial.draft.is_none());
    store.append(&id, None, &crate::store::cancelled_approval("other".into())).unwrap();
    let closed = until_chat(&mut other, |request| !request.open).await;
    assert!(closed.draft.is_none());
    assert!(!hub.has_scheduler(&id));
    revoke.send_replace(true);
    assert!(matches!(for_signal("revocation", watch.next()).await, Err(Error::Unauthorized)));
}

#[tokio::test]
async fn another_reader_sees_the_reply_marked_read_and_unread_without_admitting_a_scheduler() {
    use protocol::client::chats::{MarkRead, MarkUnread};
    use protocol::event::TurnOutcome;
    use tokio::runtime::Handle;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store().hears("s", crate::store::tests::turn_ended(TurnOutcome::Success));
    let phone = ChatsClient::new(hub.seven_for_test("phone", Handle::current()));
    let desktop = ChatsClient::new(hub.seven_for_test("desktop", Handle::current()));
    let mut watch = desktop.meta("s".into()).watch().await.unwrap();
    assert!(watch.initial.unread());
    let id = watch.initial.id.clone();
    phone.mark_read(MarkRead { id: id.clone(), through_seq: watch.initial.reading.reply_seq }).await.unwrap().unwrap();
    until_chat(&mut watch, |chat| !chat.unread()).await;
    phone.mark_unread(MarkUnread { id: id.clone() }).await.unwrap().unwrap();
    until_chat(&mut watch, ChatMeta::unread).await;
    assert!(!hub.has_scheduler(&id));
}

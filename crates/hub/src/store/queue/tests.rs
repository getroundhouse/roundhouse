use protocol::attachment::{Attachment, MediaType};
use protocol::event::EventBody;
use protocol::model::{QueueIntent, QueuedPrompt, RevisionNumber, Session, SessionId};
use protocol::prompt::{ModelSelection, Prompt, PromptFrom};

use super::*;
use crate::store::tests::store_with_session;
use crate::store::{AddedBy, SessionChange, StoreError};

fn queued(id: &str, text: &str) -> QueuedPrompt {
    QueuedPrompt {
        intent: Some(QueueIntent::PERSON),
        client_msg_id: id.into(),
        prompt: Prompt::new(text).with_selection(ModelSelection::execution(&protocol::fixtures::session("s"))),
        from: PromptFrom::Person,
        compaction: None,
    }
}

fn log(id: &str) -> Attachment {
    Attachment { id: id.into(), name: format!("{id}.log"), media_type: MediaType::Text, size_bytes: 3 }
}

fn session(store: &Store) -> Session {
    store.get_session(&"s".into()).unwrap().session
}

fn queue(store: &Store, prompt: &QueuedPrompt) -> Reading {
    let Queued::Done(queuing) = store.queue_prompt(&"s".into(), prompt).unwrap() else { panic!("refused") };
    queuing.reading
}

fn change(store: &Store, id: &str, text: &str) -> Changed {
    store.change_queued(&"s".into(), &id.into(), text, PromptFrom::Person, |_| None).unwrap()
}

fn changed(store: &Store, id: &str, text: &str) -> Reading {
    let Changed::Done(reading) = change(store, id, text) else { panic!("refused") };
    *reading
}

#[test]
fn a_prompt_inherits_execution_once_even_if_the_chat_changes_before_a_retry_or_edit() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = session(&store);
    let original = ModelSelection::execution(&chat);
    let first = QueuedPrompt { prompt: Prompt::new("first"), ..queued("a", "") };
    queue(&store, &first);
    let settings = protocol::capability::settings::Settings {
        model: Some(protocol::model::ModelName::named("another-model")),
        ..protocol::capability::settings::Settings::default()
    };
    store.set_session_settings(&chat.id, &settings, None).unwrap();
    let current = ModelSelection::execution(&session(&store));
    assert_ne!(original, current);

    assert!(!queue(&store, &first).changed);
    changed(&store, "a", "edited");
    let another = QueuedPrompt { prompt: Prompt::new("second"), ..queued("b", "") };
    queue(&store, &another);

    let saved = session(&store);
    assert_eq!(saved.queued[0].prompt.selection.as_deref(), Some(&original));
    assert_eq!(saved.queued[1].prompt.selection.as_deref(), Some(&current));
}

#[test]
fn prompts_queue_in_order_and_a_change_keeps_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    queue(&store, &queued("a", "first"));
    queue(&store, &queued("b", "second"));
    let changed = changed(&store, "a", "first, changed");

    assert!(changed.changed);
    assert_eq!(session(&store).queued, [queued("a", "first, changed"), queued("b", "second")]);
    assert_eq!(changed.session.session, session(&store), "it comes back as stored");
    assert_eq!(store.first_queued(&"s".into()).unwrap(), Some(queued("a", "first, changed")));
}

#[test]
fn queueing_a_prompt_again_is_a_retry_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "first"));

    let again = queue(&store, &queued("a", "not a change"));

    assert!(!again.changed);
    assert_eq!(session(&store).queued, [queued("a", "first")]);
}

#[test]
fn a_change_keeps_the_files_it_was_queued_with_and_can_leave_only_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let carrying = QueuedPrompt {
        intent: Some(QueueIntent::PERSON),
        client_msg_id: "a".into(),
        prompt: Prompt::carrying("look at these", vec![log("a1"), log("a2")]),
        from: PromptFrom::Person,
        compaction: None,
    };
    queue(&store, &carrying);
    queue(&store, &queued("b", "no files"));

    changed(&store, "a", "look at these, changed");
    let files_only = changed(&store, "a", " ");
    let emptied = change(&store, "b", " ");

    let kept = QueuedPrompt {
        prompt: Prompt::carrying(" ", carrying.prompt.files.clone())
            .with_selection(ModelSelection::execution(&session(&store))),
        ..carrying
    };
    assert_eq!(files_only.session.session.queued, [kept.clone(), queued("b", "no files")]);
    assert!(matches!(emptied, Changed::WouldBeEmpty));
    assert_eq!(session(&store).queued, [kept, queued("b", "no files")], "the refused change wasn't kept");
}

#[test]
fn a_change_to_a_prompt_taken_out_is_refused_rather_than_queued() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "first"));
    store.unqueue_prompt(&"s".into(), &"a".into()).unwrap();

    let late = change(&store, "a", "changed too late");

    assert!(matches!(late, Changed::NotQueued));
    assert!(session(&store).queued.is_empty());
}

#[test]
fn a_queue_kept_before_prompts_carried_files_reads_as_carrying_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let older = r#"[{"client_msg_id":"a","text":"first"}]"#;
    lock(&store.writer).execute("UPDATE chats SET queued = ? WHERE id = 's'", [older]).unwrap();

    let prompt = store.first_queued(&"s".into()).unwrap().unwrap();
    assert_eq!(prompt.intent(), QueueIntent::PERSON);
    assert_eq!(prompt, QueuedPrompt { intent: None, prompt: Prompt::new("first"), ..queued("a", "first") });
}

#[test]
fn editing_an_older_start_keeps_its_delivery_and_its_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let from = PromptFrom::Session { session: "other".into() };
    let file = store.add_attachment(&"s".into(), &log("copy"), AddedBy::Client).unwrap();
    let prompt = Prompt::carrying("Open the logs", vec![file.clone()]);
    queue(&store, &QueuedPrompt { from, prompt, intent: None, ..queued("brief", "") });

    changed(&store, "brief", "Open the parser log");

    let prompt = store.first_queued(&"s".into()).unwrap().unwrap();
    assert!(prompt.from.is_person());
    assert!(prompt.steers());
    assert_eq!(prompt.prompt.files, std::slice::from_ref(&file));
    store.unqueue_prompt(&"s".into(), &prompt.client_msg_id).unwrap();
    assert!(store.attachment(&"s".into(), &file.id).unwrap().is_none());
}

#[test]
fn an_agents_edit_doesnt_give_it_ownership_of_the_persons_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let file = store.add_attachment(&id, &log("mine"), AddedBy::Client).unwrap();
    let prompt = Prompt::carrying("Open the logs", vec![file.clone()]);
    let waiting = QueuedPrompt { prompt, ..queued("message-1", "") };
    queue(&store, &waiting);
    let editor = PromptFrom::Session { session: "other".into() };
    let changed = store.change_queued(&id, &waiting.client_msg_id, "edited", editor, |_| None).unwrap();
    assert!(matches!(changed, Changed::Done(_)));

    store.remove_queued(&id, &waiting.client_msg_id, true).unwrap();

    assert_eq!(store.attachment(&id, &file.id).unwrap(), Some(file));
}

#[test]
fn an_agent_cant_change_the_queue_after_the_chat_closes_or_the_workspace_starts_archiving() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    queue(&store, &queued("a", "original"));
    let refused = || {
        let editor = PromptFrom::Session { session: "other".into() };
        let edit = store.change_queued(&id, &"a".into(), "new", editor, |_| None);
        assert!(matches!(edit, Err(StoreError::NotFound { .. })));
        let remove = store.remove_queued(&id, &"a".into(), true);
        assert!(matches!(remove, Err(StoreError::NotFound { .. })));
        assert_eq!(session(&store).queued, [queued("a", "original")]);
    };

    store.set_session_closed(&id, Some(1)).unwrap();
    refused();
    store.set_session_closed(&id, None).unwrap();
    let mut workspace = store.get_workspace(&"w".into()).unwrap();
    workspace.status = protocol::model::WorkspaceStatus::Archiving;
    store.seed_update_workspace(&workspace).unwrap();
    refused();
}

#[test]
fn a_prompt_taken_out_of_the_queue_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "first"));
    queue(&store, &queued("b", "second"));

    let removed = store.unqueue_prompt(&"s".into(), &"a".into()).unwrap();

    assert!(removed.reading.changed);
    assert!(removed.taken_back.is_none(), "the person's takes nothing back");
    assert_eq!(session(&store).queued, [queued("b", "second")]);
}

#[test]
fn a_prompt_that_has_been_sent_cant_be_queued_or_changed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "first"));
    let prompt = EventBody::UserPrompt {
        client_msg_id: Some("a".into()),
        prompt: Prompt::new("first"),
        from: PromptFrom::Person,
    };
    store.append(&"s".into(), None, &prompt, None, Some(&"a".into()), None).unwrap();

    let refused = store.queue_prompt(&"s".into(), &queued("a", "queued again too late")).unwrap();
    let late = change(&store, "a", "changed too late");

    assert!(matches!(refused, Queued::AlreadySent));
    assert!(matches!(late, Changed::AlreadySent));
    assert!(session(&store).queued.is_empty(), "not put back");
}

#[test]
fn a_prompt_the_hub_wrote_cant_be_changed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let from = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST };
    queue(&store, &QueuedPrompt { from, intent: None, ..queued("a", "I chose B") });

    let refused = change(&store, "a", "Also rename the table");

    assert!(matches!(refused, Changed::NotWritten));
    assert_eq!(session(&store).queued[0].prompt.text, "I chose B");
}

#[test]
fn the_hold_commits_with_its_event_and_comes_off_with_another() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = session(&store).rev;
    let hold = |held| Some(SessionChange { queue_held: Some(held), ..SessionChange::default() });

    store.append(&"s".into(), None, &EventBody::Unknown, None, None, hold(true)).unwrap();
    let while_held = session(&store);
    store.append(&"s".into(), None, &EventBody::Unknown, None, None, hold(false)).unwrap();

    assert!(while_held.queue_held && while_held.rev > before, "the record changed, so clients hear of it");
    assert!(!session(&store).queue_held);
}

#[test]
fn a_queued_prompt_can_be_found_by_its_id_until_its_taken_out() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "first"));
    queue(&store, &queued("b", "second"));

    assert_eq!(store.queued_prompt(&"s".into(), &"b".into()).unwrap(), Some(queued("b", "second")));
    store.unqueue_prompt(&"s".into(), &"b".into()).unwrap();
    assert_eq!(store.queued_prompt(&"s".into(), &"b".into()).unwrap(), None);
}

#[test]
fn recording_a_queued_prompt_takes_it_out_of_the_queue_in_the_same_commit() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    queue(&store, &queued("a", "sent"));
    queue(&store, &queued("b", "still waiting"));
    let before = session(&store).rev;
    let prompt = |id: &str| EventBody::UserPrompt {
        client_msg_id: Some(id.into()),
        prompt: Prompt::new("sent"),
        from: PromptFrom::Person,
    };

    let sent = store.append(&"s".into(), None, &prompt("a"), None, Some(&"a".into()), None).unwrap();
    let typed = store.append(&"s".into(), None, &prompt("c"), None, Some(&"c".into()), None).unwrap();

    assert!(sent.dequeued && !typed.dequeued, "only a prompt that was queued comes out");
    assert_eq!(session(&store).queued, [queued("b", "still waiting")]);
    assert!(session(&store).rev > before, "the record changed, so clients hear of it");
    assert_eq!(store.sessions_with_queues().unwrap(), [SessionId::from("s")]);
    store.unqueue_prompt(&"s".into(), &"b".into()).unwrap();
    assert!(store.sessions_with_queues().unwrap().is_empty());
}

#[test]
fn a_queued_prompt_is_the_persons_as_its_queued_and_not_again_as_the_hub_sends_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    // Earlier than any clock could say, so a change can't land on the same moment.
    let forget = "UPDATE chats SET user_active_at_ms = 1; UPDATE workspaces SET user_active_at_ms = 1";
    let forget = || lock(&store.writer).execute_batch(forget).unwrap();
    let workspace = || store.get_workspace(&"w".into()).unwrap().user_active_at_ms;
    forget();

    queue(&store, &queued("a", "first"));
    let queued_at = session(&store).user_active_at_ms;
    let workspace_at = workspace();
    forget();
    let sent = EventBody::UserPrompt {
        client_msg_id: Some("a".into()),
        prompt: Prompt::new("first"),
        from: PromptFrom::Person,
    };
    let appended = store.append(&"s".into(), None, &sent, None, Some(&"a".into()), None).unwrap();

    assert!(queued_at.is_some_and(|at| at > 1), "{queued_at:?}");
    assert_eq!(workspace_at, queued_at, "its workspace moves with it");
    assert!(appended.dequeued && !appended.by_the_person);
    assert_eq!((session(&store).user_active_at_ms, workspace()), (Some(1), Some(1)));
}

/// It's another chat's agent's act, not theirs.
#[test]
fn a_prompt_another_chat_wrote_moves_nothing_of_when_the_person_was_last_active() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let forget = "UPDATE chats SET user_active_at_ms = 1; UPDATE workspaces SET user_active_at_ms = 1";
    lock(&store.writer).execute_batch(forget).unwrap();
    let from = PromptFrom::Session { session: "s-split".into() };

    queue(&store, &QueuedPrompt { from: from.clone(), intent: None, ..queued("brief", "Move the JSON parser") });
    let direct = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Also check the fixtures"), from };
    let sent = store.append(&"s".into(), None, &direct, None, None, None).unwrap();
    assert!(!sent.by_the_person);

    let workspace = store.get_workspace(&"w".into()).unwrap().user_active_at_ms;
    assert_eq!((session(&store).user_active_at_ms, workspace), (Some(1), Some(1)));
    assert_eq!(session(&store).queued.len(), 1);
}

/// Queuing the same prompt again changes nothing.
#[test]
fn queuing_a_prompt_is_when_the_chats_account_was_last_used() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let under = protocol::model::AgentAccount {
        id: Some("claude-0123456789abcdef".into()),
        logged_in: true,
        ..Default::default()
    };
    store.launched_under(&"s".into(), &under).unwrap();

    let Queued::Done(queuing) = store.queue_prompt(&"s".into(), &queued("a", "go")).unwrap() else { panic!("refused") };
    let Queued::Done(again) = store.queue_prompt(&"s".into(), &queued("a", "go")).unwrap() else { panic!("refused") };

    let used = queuing.account.and_then(|account| account.used_at_ms);
    assert_eq!(used, session(&store).user_active_at_ms);
    assert!(used.is_some());
    assert_eq!(again.account, None, "a retry changes nothing");
}
